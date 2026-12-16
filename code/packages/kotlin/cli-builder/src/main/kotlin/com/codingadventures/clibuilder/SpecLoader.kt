package com.codingadventures.clibuilder

import com.codingadventures.jsonvalue.JsonArray
import com.codingadventures.jsonvalue.JsonBool
import com.codingadventures.jsonvalue.JsonNull
import com.codingadventures.jsonvalue.JsonNumber
import com.codingadventures.jsonvalue.JsonObject
import com.codingadventures.jsonvalue.JsonString
import com.codingadventures.jsonvalue.JsonValue
import com.codingadventures.jsonvalue.JsonValueError
import com.codingadventures.jsonvalue.JsonValues
import java.io.IOException
import java.math.BigInteger
import java.nio.file.Files
import java.nio.file.Path
import java.util.ArrayDeque

internal class SpecLoader {
    private val validTypes = setOf("boolean", "count", "string", "integer", "float", "path", "file", "directory", "enum")
    private val validParsingModes = setOf("posix", "gnu", "subcommand_first", "traditional")

    fun load(specFilePath: String): CliSpec = load(Path.of(specFilePath))

    fun load(specFilePath: Path): CliSpec = try {
        loadString(Files.readString(specFilePath))
    } catch (error: IOException) {
        throw SpecError("Cannot read spec file '$specFilePath': ${error.message}", error)
    }

    fun loadString(json: String): CliSpec {
        // An empty (or whitespace-only) document is "not an object" rather than
        // "not valid JSON", exactly as it was when this loader read it with
        // Jackson (which returned a missing node for empty input).
        if (json.isBlank()) {
            throw SpecError("Spec must be a JSON object at the top level")
        }
        val root = try {
            JsonValues.parse(json)
        } catch (error: JsonValueError) {
            throw SpecError("Spec file is not valid JSON: ${error.message}", error)
        }
        if (root !is JsonObject) {
            throw SpecError("Spec must be a JSON object at the top level")
        }
        return parseSpec(root)
    }

    private fun parseSpec(root: JsonValue): CliSpec {
        val version = text(root, "cli_builder_spec_version")
            ?: throw SpecError("Missing required field: 'cli_builder_spec_version'")
        if (version != "1.0") {
            throw SpecError("Unsupported spec version '$version'. Expected '1.0'.")
        }

        val name = text(root, "name")?.takeIf { it.isNotBlank() }
            ?: throw SpecError("Missing required field: 'name'")
        val description = text(root, "description")?.takeIf { it.isNotBlank() }
            ?: throw SpecError("Missing required field: 'description'")
        val displayName = text(root, "display_name") ?: name
        val parsingMode = text(root, "parsing_mode") ?: "gnu"
        if (parsingMode !in validParsingModes) {
            throw SpecError("Invalid parsing_mode '$parsingMode'. Must be one of: $validParsingModes")
        }

        val builtinFlags = parseBuiltinFlags(get(root, "builtin_flags"))
        val globalFlags = parseFlags(array(root, "global_flags"), "global_flags", null)
        val scope = parseScope(root, "root", globalFlags.mapTo(linkedSetOf()) { it.id })

        return CliSpec(
            name = name,
            displayName = displayName,
            description = description,
            version = text(root, "version"),
            parsingMode = parsingMode,
            builtinFlags = builtinFlags,
            globalFlags = globalFlags,
            flags = scope.flags,
            arguments = scope.arguments,
            commands = scope.commands,
            mutuallyExclusiveGroups = scope.groups,
        )
    }

    private fun parseBuiltinFlags(node: JsonValue?): BuiltinFlags {
        if (node == null || node is JsonNull) {
            return BuiltinFlags(help = true, version = true)
        }
        return BuiltinFlags(
            help = booleanValue(node, "help", true),
            version = booleanValue(node, "version", true),
        )
    }

    private fun parseScope(node: JsonValue, scopeName: String, globalFlagIds: Set<String>): ScopeParts {
        val flagNodes = array(node, "flags")
        val availableIds = LinkedHashSet(globalFlagIds).apply { addAll(collectIds(flagNodes, "id")) }
        val flags = parseFlags(flagNodes, scopeName, availableIds)
        val arguments = parseArguments(array(node, "arguments"), scopeName)
        val groups = parseGroups(array(node, "mutually_exclusive_groups"), scopeName, availableIds)
        validateRequiresCycles(flags, scopeName)
        val commands = parseCommands(array(node, "commands"), scopeName, globalFlagIds)
        return ScopeParts(flags, arguments, commands, groups)
    }

    private fun parseCommands(commandsNode: List<JsonValue>, parentScope: String, globalFlagIds: Set<String>): List<CommandDef> {
        val commands = mutableListOf<CommandDef>()
        val seenIds = mutableSetOf<String>()
        val seenNames = mutableSetOf<String>()

        for (commandNode in commandsNode) {
            val id = text(commandNode, "id")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Command in scope '$parentScope' is missing required field 'id'")
            if (!seenIds.add(id)) {
                throw SpecError("Duplicate command id '$id' in scope '$parentScope'")
            }

            val name = text(commandNode, "name")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Command '$id' in scope '$parentScope' is missing 'name'")
            if (!seenNames.add(name)) {
                throw SpecError("Duplicate command name '$name' in scope '$parentScope'")
            }

            val aliases = strings(array(commandNode, "aliases"))
            for (alias in aliases) {
                if (!seenNames.add(alias)) {
                    throw SpecError("Duplicate command name/alias '$alias' in scope '$parentScope'")
                }
            }

            val description = text(commandNode, "description")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Command '$id' in scope '$parentScope' is missing 'description'")

            val scope = parseScope(commandNode, "$parentScope.$name", globalFlagIds)
            commands += CommandDef(
                id = id,
                name = name,
                description = description,
                aliases = aliases,
                inheritGlobalFlags = booleanValue(commandNode, "inherit_global_flags", true),
                flags = scope.flags,
                arguments = scope.arguments,
                commands = scope.commands,
                mutuallyExclusiveGroups = scope.groups,
            )
        }

        return commands
    }

    private fun parseFlags(flagsNode: List<JsonValue>, scopeName: String, availableIds: Set<String>?): List<FlagDef> {
        val flags = mutableListOf<FlagDef>()
        val seenIds = mutableSetOf<String>()

        for (flagNode in flagsNode) {
            val id = text(flagNode, "id")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Flag in scope '$scopeName' is missing required field 'id'")
            if (!seenIds.add(id)) {
                throw SpecError("Duplicate flag id '$id' in scope '$scopeName'")
            }

            val shortName = text(flagNode, "short")
            val longName = text(flagNode, "long")
            val singleDashLong = text(flagNode, "single_dash_long")
            if (shortName == null && longName == null && singleDashLong == null) {
                throw SpecError("Flag '$id' in scope '$scopeName' must have at least one of 'short', 'long', or 'single_dash_long'")
            }

            val description = text(flagNode, "description")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Flag '$id' in scope '$scopeName' is missing 'description'")
            val type = text(flagNode, "type")
            if (type == null || type !in validTypes) {
                throw SpecError("Flag '$id' has invalid type '$type'. Must be one of: $validTypes")
            }

            val enumValues = strings(array(flagNode, "enum_values"))
            if (type == "enum" && enumValues.isEmpty()) {
                throw SpecError("Flag '$id' has type 'enum' but 'enum_values' is missing or empty in scope '$scopeName'")
            }

            val defaultWhenPresent = text(flagNode, "default_when_present")
            if (defaultWhenPresent != null) {
                if (type != "enum") {
                    throw SpecError("Flag '$id' in scope '$scopeName' has 'default_when_present' but type is '$type' (only 'enum' supports this field)")
                }
                if (defaultWhenPresent !in enumValues) {
                    throw SpecError("Flag '$id' in scope '$scopeName' has default_when_present='$defaultWhenPresent' which is not in enum_values: $enumValues")
                }
            }

            val conflictsWith = strings(array(flagNode, "conflicts_with"))
            val requires = strings(array(flagNode, "requires"))
            val requiredUnless = strings(array(flagNode, "required_unless"))
            availableIds?.let {
                conflictsWith.forEach { refId ->
                    if (refId !in it) {
                        throw SpecError("Flag '$id' in scope '$scopeName' references unknown flag '$refId' in 'conflicts_with'")
                    }
                }
                requires.forEach { refId ->
                    if (refId !in it) {
                        throw SpecError("Flag '$id' in scope '$scopeName' references unknown flag '$refId' in 'requires'")
                    }
                }
            }

            flags += FlagDef(
                id = id,
                shortName = shortName,
                longName = longName,
                singleDashLong = singleDashLong,
                description = description,
                type = type,
                required = booleanValue(flagNode, "required", false),
                defaultValue = value(get(flagNode, "default")),
                valueName = text(flagNode, "value_name"),
                enumValues = enumValues,
                conflictsWith = conflictsWith,
                requires = requires,
                requiredUnless = requiredUnless,
                repeatable = booleanValue(flagNode, "repeatable", false),
                defaultWhenPresent = defaultWhenPresent,
            )
        }

        return flags
    }

    private fun parseArguments(argumentsNode: List<JsonValue>, scopeName: String): List<ArgumentDef> {
        val arguments = mutableListOf<ArgumentDef>()
        val seenIds = mutableSetOf<String>()
        var seenVariadic = false

        for (argumentNode in argumentsNode) {
            val id = text(argumentNode, "id")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Argument in scope '$scopeName' is missing required field 'id'")
            if (!seenIds.add(id)) {
                throw SpecError("Duplicate argument id '$id' in scope '$scopeName'")
            }

            val displayName = text(argumentNode, "display_name") ?: text(argumentNode, "name")
            if (displayName.isNullOrBlank()) {
                throw SpecError("Argument '$id' in scope '$scopeName' is missing 'display_name'")
            }
            val description = text(argumentNode, "description")?.takeIf { it.isNotBlank() }
                ?: throw SpecError("Argument '$id' in scope '$scopeName' is missing 'description'")
            val type = text(argumentNode, "type")
            if (type == null || type !in validTypes) {
                throw SpecError("Argument '$id' has invalid type '$type'. Must be one of: $validTypes")
            }

            val enumValues = strings(array(argumentNode, "enum_values"))
            if (type == "enum" && enumValues.isEmpty()) {
                throw SpecError("Argument '$id' has type 'enum' but 'enum_values' is missing or empty in scope '$scopeName'")
            }

            val required = booleanValue(argumentNode, "required", true)
            val variadic = booleanValue(argumentNode, "variadic", false)
            if (variadic) {
                if (seenVariadic) {
                    throw SpecError("Scope '$scopeName' has more than one variadic argument. At most one argument per scope may be variadic.")
                }
                seenVariadic = true
            }

            arguments += ArgumentDef(
                id = id,
                displayName = displayName,
                description = description,
                type = type,
                required = required,
                variadic = variadic,
                variadicMin = intValue(argumentNode, "variadic_min", if (required) 1 else 0),
                variadicMax = nullableInt(get(argumentNode, "variadic_max"), "variadic_max"),
                defaultValue = value(get(argumentNode, "default")),
                enumValues = enumValues,
                requiredUnlessFlag = strings(array(argumentNode, "required_unless_flag")),
            )
        }

        return arguments
    }

    private fun parseGroups(groupsNode: List<JsonValue>, scopeName: String, availableIds: Set<String>): List<ExclusiveGroupDef> =
        buildList {
            for (groupNode in groupsNode) {
                val id = text(groupNode, "id")?.takeIf { it.isNotBlank() }
                    ?: throw SpecError("Exclusive group in scope '$scopeName' is missing 'id'")
                val flagIds = strings(array(groupNode, "flag_ids"))
                if (flagIds.isEmpty()) {
                    throw SpecError("Exclusive group '$id' in scope '$scopeName' has empty 'flag_ids'")
                }
                for (refId in flagIds) {
                    if (refId !in availableIds) {
                        throw SpecError("Exclusive group '$id' in scope '$scopeName' references unknown flag '$refId'")
                    }
                }
                add(ExclusiveGroupDef(id, flagIds, booleanValue(groupNode, "required", false)))
            }
        }

    private fun validateRequiresCycles(flags: List<FlagDef>, scopeName: String) {
        val ids = flags.mapTo(linkedSetOf()) { it.id }
        for (flag in flags) {
            val visited = mutableSetOf<String>()
            val stack = ArrayDeque<String>()
            stack.add(flag.id)
            while (stack.isNotEmpty()) {
                val current = stack.removeLast()
                if (!visited.add(current)) continue
                flags.firstOrNull { it.id == current }?.requires?.forEach { dependency ->
                    if (dependency !in ids) return@forEach
                    if (dependency == flag.id) {
                        throw SpecError("Circular 'requires' dependency detected in scope '$scopeName'. Check for flags that mutually require each other.")
                    }
                    stack.add(dependency)
                }
            }
        }
    }

    // Reading the JSON tree
    //
    // This loader used to read specs with Jackson, whose tree nodes coerce
    // loosely: asText() turns a number into its digits, asBoolean() accepts
    // the strings "true"/"false" and non-zero integers, asInt() accepts numeric
    // strings. Spec files in the wild lean on none of that, but the loader's
    // behaviour for them is part of what was shipped, so the helpers below
    // reproduce the same coercions over json-value's JsonValue tree.

    /** Child of a JSON object, or null when [node] is not an object or has no such key. */
    private fun get(node: JsonValue?, fieldName: String): JsonValue? =
        (node as? JsonObject)?.get(fieldName)

    /** Like [get] but a JSON null reads as absent, as a missing key does. */
    private fun present(node: JsonValue?, fieldName: String): JsonValue? =
        get(node, fieldName)?.takeUnless { it is JsonNull }

    private fun asText(node: JsonValue): String = when (node) {
        is JsonString -> node.value()
        is JsonNumber -> node.value().toString()
        is JsonBool -> node.value().toString()
        else -> "" // objects, arrays and null have no text form
    }

    private fun text(node: JsonValue?, fieldName: String): String? =
        present(node, fieldName)?.let { asText(it) }

    private fun array(node: JsonValue?, fieldName: String): List<JsonValue> {
        val child = present(node, fieldName) ?: return emptyList()
        if (child !is JsonArray) {
            throw SpecError("Field '$fieldName' must be a JSON array")
        }
        return child.elements()
    }

    private fun booleanValue(node: JsonValue?, fieldName: String, defaultValue: Boolean): Boolean =
        when (val child = present(node, fieldName)) {
            null -> defaultValue
            is JsonBool -> child.value()
            is JsonString -> when (child.value().trim()) {
                "true" -> true
                "false" -> false
                else -> defaultValue
            }
            // Integers are "true" when non-zero; decimals carry no truth value.
            is JsonNumber -> if (child.isInteger) child.toBigInteger().signum() != 0 else defaultValue
            else -> defaultValue
        }

    private fun intValue(node: JsonValue?, fieldName: String, defaultValue: Int): Int =
        present(node, fieldName)?.let { asInt(it, fieldName, defaultValue) } ?: defaultValue

    private fun nullableInt(node: JsonValue?, fieldName: String): Int? =
        if (node == null || node is JsonNull) null else asInt(node, fieldName, 0)

    /**
     * Numbers and numeric strings are read as ints; anything else is the default. A value that does
     * not fit an int is an error: Jackson wrapped integers (4294967297 became 1) and saturated
     * decimals, which silently turned a bad bound into a different, plausible one.
     */
    private fun asInt(node: JsonValue, fieldName: String, defaultValue: Int): Int = when (node) {
        is JsonNumber -> if (node.isInteger) exactInt(node.toBigInteger(), fieldName) else exactInt(node.doubleValue(), fieldName)
        is JsonString -> parseAsInt(node.value(), fieldName, defaultValue)
        else -> defaultValue
    }

    private fun exactInt(value: BigInteger, fieldName: String): Int =
        try {
            value.intValueExact()
        } catch (_: ArithmeticException) {
            throw SpecError("Field '$fieldName' is out of range for a 32-bit integer: $value")
        }

    /** A decimal truncates toward zero, as a cast does, but only inside the int range. */
    private fun exactInt(value: Double, fieldName: String): Int {
        if (!(value > Int.MIN_VALUE - 1.0 && value < Int.MAX_VALUE + 1.0)) {
            throw SpecError("Field '$fieldName' is out of range for a 32-bit integer: $value")
        }
        return value.toInt()
    }

    /** Decimal digits in Int.MAX_VALUE (2147483647). */
    private val MAX_INT_DIGITS = 10

    private fun parseAsInt(raw: String, fieldName: String, defaultValue: Int): Int {
        val text = raw.trim().removePrefix("+")
        val digits = text.removePrefix("-")
        val digitsOnly = digits.all { it in '0'..'9' }
        // A JSON string is not bound by json-value's number-length cap, and
        // BigInteger(String) is quadratic in the digit count; an Int has at most
        // 10 significant digits, so anything longer is out of range without
        // parsing it (and without echoing a megabyte of digits).
        if (digitsOnly && digits.trimStart('0').length > MAX_INT_DIGITS) {
            throw SpecError("Field '$fieldName' is out of range for a 32-bit integer")
        }
        return try {
            if (digitsOnly) exactInt(BigInteger(text), fieldName) else exactInt(java.lang.Double.parseDouble(text), fieldName)
        } catch (_: NumberFormatException) {
            defaultValue
        }
    }

    private fun exactLong(value: BigInteger): Long =
        try {
            value.longValueExact()
        } catch (_: ArithmeticException) {
            throw SpecError("Default value is out of range for a 64-bit integer: $value")
        }

    private fun collectIds(nodes: List<JsonValue>, fieldName: String): Set<String> =
        nodes.mapNotNullTo(linkedSetOf()) { text(it, fieldName) }

    private fun strings(arrayNode: List<JsonValue>): List<String> =
        arrayNode.filterNot { it is JsonNull }.map { asText(it) }

    private fun value(node: JsonValue?): Any? = when (node) {
        null, is JsonNull -> null
        is JsonBool -> node.value()
        is JsonNumber -> if (node.isInteger) exactLong(node.toBigInteger()) else node.doubleValue()
        is JsonArray -> node.elements().map { value(it) }
        else -> asText(node)
    }

    private data class ScopeParts(
        val flags: List<FlagDef>,
        val arguments: List<ArgumentDef>,
        val commands: List<CommandDef>,
        val groups: List<ExclusiveGroupDef>,
    )
}
