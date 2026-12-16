package com.codingadventures.clibuilder;

import com.codingadventures.jsonvalue.JsonArray;
import com.codingadventures.jsonvalue.JsonBool;
import com.codingadventures.jsonvalue.JsonNull;
import com.codingadventures.jsonvalue.JsonNumber;
import com.codingadventures.jsonvalue.JsonObject;
import com.codingadventures.jsonvalue.JsonString;
import com.codingadventures.jsonvalue.JsonValue;
import com.codingadventures.jsonvalue.JsonValueError;
import com.codingadventures.jsonvalue.JsonValues;

import java.io.IOException;
import java.math.BigInteger;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;

final class SpecLoader {
    private static final Set<String> VALID_TYPES = Set.of(
            "boolean", "count", "string", "integer", "float", "path", "file", "directory", "enum"
    );
    private static final Set<String> VALID_PARSING_MODES = Set.of(
            "posix", "gnu", "subcommand_first", "traditional"
    );

    CliSpec load(String specFilePath) {
        return load(Path.of(specFilePath));
    }

    CliSpec load(Path specFilePath) {
        try {
            return loadString(Files.readString(specFilePath));
        } catch (IOException error) {
            throw new SpecError("Cannot read spec file '" + specFilePath + "': " + error.getMessage(), error);
        }
    }

    CliSpec loadString(String json) {
        // An empty (or whitespace-only) document is "not an object" rather than
        // "not valid JSON", exactly as it was when this loader read it with
        // Jackson (which returned a missing node for empty input).
        if (json != null && json.isBlank()) {
            throw new SpecError("Spec must be a JSON object at the top level");
        }
        JsonValue root;
        try {
            root = JsonValues.parse(json);
        } catch (JsonValueError error) {
            throw new SpecError("Spec file is not valid JSON: " + error.getMessage(), error);
        }
        if (!(root instanceof JsonObject)) {
            throw new SpecError("Spec must be a JSON object at the top level");
        }
        return parseSpec(root);
    }

    private CliSpec parseSpec(JsonValue root) {
        String version = text(root, "cli_builder_spec_version");
        if (version == null) {
            throw new SpecError("Missing required field: 'cli_builder_spec_version'");
        }
        if (!Objects.equals(version, "1.0")) {
            throw new SpecError("Unsupported spec version '" + version + "'. Expected '1.0'.");
        }

        String name = text(root, "name");
        if (name == null || name.isBlank()) {
            throw new SpecError("Missing required field: 'name'");
        }
        String description = text(root, "description");
        if (description == null || description.isBlank()) {
            throw new SpecError("Missing required field: 'description'");
        }

        String displayName = defaulted(text(root, "display_name"), name);
        String parsingMode = defaulted(text(root, "parsing_mode"), "gnu");
        if (!VALID_PARSING_MODES.contains(parsingMode)) {
            throw new SpecError("Invalid parsing_mode '" + parsingMode + "'. Must be one of: " + VALID_PARSING_MODES);
        }

        BuiltinFlags builtinFlags = parseBuiltinFlags(get(root, "builtin_flags"));
        List<FlagDef> globalFlags = parseFlags(array(root, "global_flags"), "global_flags", null);
        Set<String> globalFlagIds = ids(globalFlags);
        ScopeParts scope = parseScope(root, "root", globalFlagIds);

        return new CliSpec(
                name,
                displayName,
                description,
                text(root, "version"),
                parsingMode,
                builtinFlags,
                globalFlags,
                scope.flags(),
                scope.arguments(),
                scope.commands(),
                scope.groups()
        );
    }

    private BuiltinFlags parseBuiltinFlags(JsonValue node) {
        if (node == null || node instanceof JsonNull) {
            return new BuiltinFlags(true, true);
        }
        return new BuiltinFlags(booleanValue(node, "help", true), booleanValue(node, "version", true));
    }

    private ScopeParts parseScope(JsonValue node, String scopeName, Set<String> globalFlagIds) {
        List<JsonValue> flagNodes = array(node, "flags");
        Set<String> localFlagIds = collectIds(flagNodes, "id");
        Set<String> availableIds = new LinkedHashSet<>(globalFlagIds);
        availableIds.addAll(localFlagIds);

        List<FlagDef> flags = parseFlags(flagNodes, scopeName, availableIds);
        List<ArgumentDef> arguments = parseArguments(array(node, "arguments"), scopeName);
        List<ExclusiveGroupDef> groups = parseGroups(array(node, "mutually_exclusive_groups"), scopeName, availableIds);
        validateRequiresCycles(flags, scopeName);
        List<CommandDef> commands = parseCommands(array(node, "commands"), scopeName, globalFlagIds);
        return new ScopeParts(flags, arguments, commands, groups);
    }

    private List<CommandDef> parseCommands(List<JsonValue> commandsNode, String parentScope, Set<String> globalFlagIds) {
        List<CommandDef> commands = new ArrayList<>();
        Set<String> seenIds = new HashSet<>();
        Set<String> seenNames = new HashSet<>();

        for (JsonValue cmdNode : commandsNode) {
            String id = text(cmdNode, "id");
            if (id == null || id.isBlank()) {
                throw new SpecError("Command in scope '" + parentScope + "' is missing required field 'id'");
            }
            if (!seenIds.add(id)) {
                throw new SpecError("Duplicate command id '" + id + "' in scope '" + parentScope + "'");
            }

            String name = text(cmdNode, "name");
            if (name == null || name.isBlank()) {
                throw new SpecError("Command '" + id + "' in scope '" + parentScope + "' is missing 'name'");
            }
            if (!seenNames.add(name)) {
                throw new SpecError("Duplicate command name '" + name + "' in scope '" + parentScope + "'");
            }

            List<String> aliases = strings(array(cmdNode, "aliases"));
            for (String alias : aliases) {
                if (!seenNames.add(alias)) {
                    throw new SpecError("Duplicate command name/alias '" + alias + "' in scope '" + parentScope + "'");
                }
            }

            String description = text(cmdNode, "description");
            if (description == null || description.isBlank()) {
                throw new SpecError("Command '" + id + "' in scope '" + parentScope + "' is missing 'description'");
            }

            String scopeName = parentScope + "." + name;
            ScopeParts scope = parseScope(cmdNode, scopeName, globalFlagIds);
            commands.add(new CommandDef(
                    id,
                    name,
                    description,
                    aliases,
                    booleanValue(cmdNode, "inherit_global_flags", true),
                    scope.flags(),
                    scope.arguments(),
                    scope.commands(),
                    scope.groups()
            ));
        }

        return commands;
    }

    private List<FlagDef> parseFlags(List<JsonValue> flagsNode, String scopeName, Set<String> availableIds) {
        List<FlagDef> flags = new ArrayList<>();
        Set<String> seenIds = new HashSet<>();

        for (JsonValue flagNode : flagsNode) {
            String id = text(flagNode, "id");
            if (id == null || id.isBlank()) {
                throw new SpecError("Flag in scope '" + scopeName + "' is missing required field 'id'");
            }
            if (!seenIds.add(id)) {
                throw new SpecError("Duplicate flag id '" + id + "' in scope '" + scopeName + "'");
            }

            String shortName = text(flagNode, "short");
            String longName = text(flagNode, "long");
            String singleDashLong = text(flagNode, "single_dash_long");
            if (shortName == null && longName == null && singleDashLong == null) {
                throw new SpecError(
                        "Flag '" + id + "' in scope '" + scopeName
                                + "' must have at least one of 'short', 'long', or 'single_dash_long'"
                );
            }

            String description = text(flagNode, "description");
            if (description == null || description.isBlank()) {
                throw new SpecError("Flag '" + id + "' in scope '" + scopeName + "' is missing 'description'");
            }
            String type = text(flagNode, "type");
            if (type == null || !VALID_TYPES.contains(type)) {
                throw new SpecError("Flag '" + id + "' has invalid type '" + type + "'. Must be one of: " + VALID_TYPES);
            }

            List<String> enumValues = strings(array(flagNode, "enum_values"));
            if ("enum".equals(type) && enumValues.isEmpty()) {
                throw new SpecError(
                        "Flag '" + id + "' has type 'enum' but 'enum_values' is missing or empty in scope '" + scopeName + "'"
                );
            }

            String defaultWhenPresent = text(flagNode, "default_when_present");
            if (defaultWhenPresent != null) {
                if (!"enum".equals(type)) {
                    throw new SpecError(
                            "Flag '" + id + "' in scope '" + scopeName + "' has 'default_when_present' but type is '"
                                    + type + "' (only 'enum' supports this field)"
                    );
                }
                if (!enumValues.contains(defaultWhenPresent)) {
                    throw new SpecError(
                            "Flag '" + id + "' in scope '" + scopeName + "' has default_when_present='"
                                    + defaultWhenPresent + "' which is not in enum_values: " + enumValues
                    );
                }
            }

            List<String> conflictsWith = strings(array(flagNode, "conflicts_with"));
            List<String> requires = strings(array(flagNode, "requires"));
            List<String> requiredUnless = strings(array(flagNode, "required_unless"));
            if (availableIds != null) {
                for (String refId : conflictsWith) {
                    if (!availableIds.contains(refId)) {
                        throw new SpecError(
                                "Flag '" + id + "' in scope '" + scopeName
                                        + "' references unknown flag '" + refId + "' in 'conflicts_with'"
                        );
                    }
                }
                for (String refId : requires) {
                    if (!availableIds.contains(refId)) {
                        throw new SpecError(
                                "Flag '" + id + "' in scope '" + scopeName
                                        + "' references unknown flag '" + refId + "' in 'requires'"
                        );
                    }
                }
            }

            flags.add(new FlagDef(
                    id,
                    shortName,
                    longName,
                    singleDashLong,
                    description,
                    type,
                    booleanValue(flagNode, "required", false),
                    value(get(flagNode, "default")),
                    text(flagNode, "value_name"),
                    enumValues,
                    conflictsWith,
                    requires,
                    requiredUnless,
                    booleanValue(flagNode, "repeatable", false),
                    defaultWhenPresent
            ));
        }

        return flags;
    }

    private List<ArgumentDef> parseArguments(List<JsonValue> argumentsNode, String scopeName) {
        List<ArgumentDef> arguments = new ArrayList<>();
        Set<String> seenIds = new HashSet<>();
        boolean seenVariadic = false;

        for (JsonValue argumentNode : argumentsNode) {
            String id = text(argumentNode, "id");
            if (id == null || id.isBlank()) {
                throw new SpecError("Argument in scope '" + scopeName + "' is missing required field 'id'");
            }
            if (!seenIds.add(id)) {
                throw new SpecError("Duplicate argument id '" + id + "' in scope '" + scopeName + "'");
            }

            String displayName = defaulted(text(argumentNode, "display_name"), text(argumentNode, "name"));
            if (displayName == null || displayName.isBlank()) {
                throw new SpecError("Argument '" + id + "' in scope '" + scopeName + "' is missing 'display_name'");
            }
            String description = text(argumentNode, "description");
            if (description == null || description.isBlank()) {
                throw new SpecError("Argument '" + id + "' in scope '" + scopeName + "' is missing 'description'");
            }
            String type = text(argumentNode, "type");
            if (type == null || !VALID_TYPES.contains(type)) {
                throw new SpecError(
                        "Argument '" + id + "' has invalid type '" + type + "'. Must be one of: " + VALID_TYPES
                );
            }

            List<String> enumValues = strings(array(argumentNode, "enum_values"));
            if ("enum".equals(type) && enumValues.isEmpty()) {
                throw new SpecError(
                        "Argument '" + id + "' has type 'enum' but 'enum_values' is missing or empty in scope '"
                                + scopeName + "'"
                );
            }

            boolean required = booleanValue(argumentNode, "required", true);
            boolean variadic = booleanValue(argumentNode, "variadic", false);
            if (variadic) {
                if (seenVariadic) {
                    throw new SpecError(
                            "Scope '" + scopeName + "' has more than one variadic argument. At most one argument per scope may be variadic."
                    );
                }
                seenVariadic = true;
            }

            int variadicMin = intValue(argumentNode, "variadic_min", required ? 1 : 0);
            Integer variadicMax = nullableInt(get(argumentNode, "variadic_max"), "variadic_max");
            arguments.add(new ArgumentDef(
                    id,
                    displayName,
                    description,
                    type,
                    required,
                    variadic,
                    variadicMin,
                    variadicMax,
                    value(get(argumentNode, "default")),
                    enumValues,
                    strings(array(argumentNode, "required_unless_flag"))
            ));
        }

        return arguments;
    }

    private List<ExclusiveGroupDef> parseGroups(List<JsonValue> groupsNode, String scopeName, Set<String> availableIds) {
        List<ExclusiveGroupDef> groups = new ArrayList<>();
        for (JsonValue groupNode : groupsNode) {
            String id = text(groupNode, "id");
            if (id == null || id.isBlank()) {
                throw new SpecError("Exclusive group in scope '" + scopeName + "' is missing 'id'");
            }
            List<String> flagIds = strings(array(groupNode, "flag_ids"));
            if (flagIds.isEmpty()) {
                throw new SpecError("Exclusive group '" + id + "' in scope '" + scopeName + "' has empty 'flag_ids'");
            }
            for (String refId : flagIds) {
                if (!availableIds.contains(refId)) {
                    throw new SpecError(
                            "Exclusive group '" + id + "' in scope '" + scopeName + "' references unknown flag '" + refId + "'"
                    );
                }
            }
            groups.add(new ExclusiveGroupDef(id, flagIds, booleanValue(groupNode, "required", false)));
        }
        return groups;
    }

    private void validateRequiresCycles(List<FlagDef> flags, String scopeName) {
        Set<String> ids = ids(flags);
        for (FlagDef flag : flags) {
            Set<String> visited = new HashSet<>();
            ArrayDeque<String> stack = new ArrayDeque<>();
            stack.push(flag.id());
            while (!stack.isEmpty()) {
                String current = stack.pop();
                if (!visited.add(current)) {
                    continue;
                }
                for (FlagDef candidate : flags) {
                    if (candidate.id().equals(current)) {
                        for (String dependency : candidate.requires()) {
                            if (!ids.contains(dependency)) {
                                continue;
                            }
                            if (dependency.equals(flag.id())) {
                                throw new SpecError(
                                        "Circular 'requires' dependency detected in scope '" + scopeName
                                                + "'. Check for flags that mutually require each other."
                                );
                            }
                            stack.push(dependency);
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Reading the JSON tree
    //
    // This loader used to read specs with Jackson, whose tree nodes coerce
    // loosely: asText() turns a number into its digits, asBoolean() accepts
    // the strings "true"/"false" and non-zero numbers, asInt() accepts numeric
    // strings. Spec files in the wild lean on none of that, but the loader's
    // behaviour for them is part of what was shipped, so the helpers below
    // reproduce the same coercions over json-value's JsonValue tree.
    // ------------------------------------------------------------------

    /** Child of a JSON object, or null when {@code node} is not an object or has no such key. */
    private static JsonValue get(JsonValue node, String fieldName) {
        return node instanceof JsonObject object ? object.get(fieldName) : null;
    }

    /** Like {@link #get} but a JSON null reads as absent, as a missing key does. */
    private static JsonValue present(JsonValue node, String fieldName) {
        JsonValue child = get(node, fieldName);
        return child == null || child instanceof JsonNull ? null : child;
    }

    private static String asText(JsonValue node) {
        return switch (node) {
            case JsonString string -> string.value();
            case JsonNumber number -> number.value().toString();
            case JsonBool bool -> Boolean.toString(bool.value());
            default -> ""; // objects, arrays and null have no text form
        };
    }

    private static String text(JsonValue node, String fieldName) {
        JsonValue child = present(node, fieldName);
        return child == null ? null : asText(child);
    }

    private static List<JsonValue> array(JsonValue node, String fieldName) {
        JsonValue child = present(node, fieldName);
        if (child == null) {
            return List.of();
        }
        if (!(child instanceof JsonArray array)) {
            throw new SpecError("Field '" + fieldName + "' must be a JSON array");
        }
        return array.elements();
    }

    private static String defaulted(String value, String defaultValue) {
        return value == null ? defaultValue : value;
    }

    private static boolean booleanValue(JsonValue node, String fieldName, boolean defaultValue) {
        JsonValue child = present(node, fieldName);
        if (child == null) {
            return defaultValue;
        }
        return switch (child) {
            case JsonBool bool -> bool.value();
            case JsonString string -> switch (string.value().trim()) {
                case "true" -> true;
                case "false" -> false;
                default -> defaultValue;
            };
            // Integers are "true" when non-zero; decimals carry no truth value.
            case JsonNumber number when number.isInteger() -> number.toBigInteger().signum() != 0;
            default -> defaultValue;
        };
    }

    private static int intValue(JsonValue node, String fieldName, int defaultValue) {
        JsonValue child = present(node, fieldName);
        return child == null ? defaultValue : asInt(child, fieldName, defaultValue);
    }

    private static Integer nullableInt(JsonValue node, String fieldName) {
        if (node == null || node instanceof JsonNull) {
            return null;
        }
        return asInt(node, fieldName, 0);
    }

    /**
     * Numbers and numeric strings are read as ints; anything else is the default. A value that does
     * not fit an int is an error: Jackson wrapped integers (4294967297 became 1) and saturated
     * decimals, which silently turned a bad bound into a different, plausible one.
     */
    private static int asInt(JsonValue node, String fieldName, int defaultValue) {
        return switch (node) {
            case JsonNumber number -> number.isInteger()
                    ? exactInt(number.toBigInteger(), fieldName)
                    : exactInt(number.doubleValue(), fieldName);
            case JsonString string -> parseAsInt(string.value(), fieldName, defaultValue);
            default -> defaultValue;
        };
    }

    private static int exactInt(BigInteger value, String fieldName) {
        try {
            return value.intValueExact();
        } catch (ArithmeticException tooBig) {
            throw new SpecError("Field '" + fieldName + "' is out of range for a 32-bit integer: " + value);
        }
    }

    /** A decimal truncates toward zero, as a cast does, but only inside the int range. */
    private static int exactInt(double value, String fieldName) {
        if (!(value > Integer.MIN_VALUE - 1.0 && value < Integer.MAX_VALUE + 1.0)) {
            throw new SpecError("Field '" + fieldName + "' is out of range for a 32-bit integer: " + value);
        }
        return (int) value;
    }

    /** Decimal digits in Integer.MAX_VALUE (2147483647). */
    private static final int MAX_INT_DIGITS = 10;

    /** Digits from {@code from} onward, not counting leading zeros. */
    private static int significantDigits(String text, int from) {
        int i = from;
        while (i < text.length() && text.charAt(i) == '0') {
            i++;
        }
        return text.length() - i;
    }

    private static int parseAsInt(String raw, String fieldName, int defaultValue) {
        String text = raw.trim();
        if (text.startsWith("+")) {
            text = text.substring(1);
        }
        int firstDigit = text.startsWith("-") ? 1 : 0;
        boolean digitsOnly = true;
        for (int i = firstDigit; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c < '0' || c > '9') {
                digitsOnly = false;
                break;
            }
        }
        if (digitsOnly && significantDigits(text, firstDigit) > MAX_INT_DIGITS) {
            // A JSON string is not bound by json-value's number-length cap, and
            // new BigInteger(String) is quadratic in the digit count; an int has
            // at most 10 significant digits, so anything longer is out of range
            // without parsing it (and without echoing a megabyte of digits).
            throw new SpecError("Field '" + fieldName + "' is out of range for a 32-bit integer");
        }
        try {
            return digitsOnly ? exactInt(new BigInteger(text), fieldName) : exactInt(Double.parseDouble(text), fieldName);
        } catch (NumberFormatException notANumber) {
            return defaultValue;
        }
    }

    private static Set<String> ids(List<FlagDef> flags) {
        Set<String> ids = new LinkedHashSet<>();
        for (FlagDef flag : flags) {
            ids.add(flag.id());
        }
        return ids;
    }

    private static Set<String> collectIds(List<JsonValue> nodes, String fieldName) {
        Set<String> ids = new LinkedHashSet<>();
        for (JsonValue node : nodes) {
            String id = text(node, fieldName);
            if (id != null) {
                ids.add(id);
            }
        }
        return ids;
    }

    private static long exactLong(BigInteger value) {
        try {
            return value.longValueExact();
        } catch (ArithmeticException tooBig) {
            throw new SpecError("Default value is out of range for a 64-bit integer: " + value);
        }
    }

    private static List<String> strings(List<JsonValue> arrayNode) {
        List<String> values = new ArrayList<>();
        for (JsonValue item : arrayNode) {
            if (!(item instanceof JsonNull)) {
                values.add(asText(item));
            }
        }
        return values;
    }

    private static Object value(JsonValue node) {
        return switch (node) {
            case null -> null;
            case JsonNull ignored -> null;
            case JsonBool bool -> bool.value();
            case JsonNumber number -> number.isInteger() ? (Object) exactLong(number.toBigInteger()) : (Object) number.doubleValue();
            case JsonArray array -> {
                List<Object> values = new ArrayList<>();
                for (JsonValue child : array.elements()) {
                    values.add(value(child));
                }
                yield List.copyOf(values);
            }
            default -> asText(node);
        };
    }

    private record ScopeParts(
            List<FlagDef> flags,
            List<ArgumentDef> arguments,
            List<CommandDef> commands,
            List<ExclusiveGroupDef> groups
    ) {
    }
}
