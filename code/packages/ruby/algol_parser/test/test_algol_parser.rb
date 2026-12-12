# frozen_string_literal: true

require_relative "test_helper"

# ================================================================
# Tests for the ALGOL 60 Parser
# ================================================================
#
# These tests verify that the grammar-driven parser, when loaded
# with algol.grammar, correctly builds Abstract Syntax Trees from
# ALGOL 60 source text.
#
# The grammar-driven parser produces generic ASTNode objects:
#
#   ASTNode(rule_name: "program", children: [...])
#
# Each node records which grammar rule produced it and its matched
# children (which can be tokens or other ASTNodes). This differs
# from a hand-written parser's typed nodes (Block, AssignStmt) but
# captures the same structural information.
#
# ALGOL 60's grammar (algol.grammar) has these top-level rules:
#   - program:     = block
#   - block:       = BEGIN { declaration ; } statement { ; statement } END
#   - declaration: type_decl | array_decl | switch_decl | procedure_decl
#   - statement:   [ label : ] unlabeled_stmt | cond_stmt
#
# Key ALGOL 60 grammar features tested:
#   - Keyword token detection (begin/end as block delimiters)
#   - Type declarations (integer, real, boolean, string)
#   - Assignment statements
#   - If/then/else conditionals (dangling-else avoidance)
#   - For loops with step/until
#   - Procedure declarations and calls
#   - Arithmetic expressions with operator precedence
#   - Boolean expressions with operator precedence
# ================================================================

module CodingAdventures
  module AlgolParserTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers

    ASTNode = CodingAdventures::Parser::ASTNode

    INTEGER_LIT_TYPE = "INTEGER_LIT"
    REAL_LIT_TYPE = "REAL_LIT"
    STRING_LIT_TYPE = "STRING_LIT"
    IDENT_TYPE = "NAME"
    ASSIGN_TYPE = "ASSIGN"

    def self.parse(source)
      CodingAdventures::AlgolParser.parse(source)
    end

    # Recursively collect all Token objects from an AST.
    def self.collect_tokens(node)
      tokens = []
      return tokens unless node.is_a?(ASTNode)

      node.children.each do |child|
        if child.is_a?(CodingAdventures::Lexer::Token)
          tokens << child
        elsif child.is_a?(ASTNode)
          tokens.concat(collect_tokens(child))
        end
      end
      tokens
    end

    # Find all ASTNode descendants with a given rule_name.
    def self.find_nodes_by_rule(node, rule_name)
      results = []
      return results unless node.is_a?(ASTNode)

      results << node if node.rule_name == rule_name
      node.children.each do |child|
        results.concat(find_nodes_by_rule(child, rule_name)) if child.is_a?(ASTNode)
      end
      results
    end

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      # ------------------------------------------------------------------
      # Minimal program
      # ------------------------------------------------------------------

      suite.add("algol_parser/minimal_program") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 42 end")
          expect(ast.rule_name).to_equal("program")
          block_nodes = find_nodes_by_rule(ast, "block")
          expect(block_nodes.length).to_be_greater_than_or_equal(1)
        end
      end

      suite.add("algol_parser/program_root_rule") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 42 end")
          expect(ast.rule_name).to_equal("program")
        end
      end

      suite.add("algol_parser/block_has_begin_and_end_tokens") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 42 end")
          values = collect_tokens(ast).map(&:value)
          expect(values).to_contain("begin")
          expect(values).to_contain("end")
        end
      end

      # ------------------------------------------------------------------
      # Type declarations
      # ------------------------------------------------------------------

      suite.add("algol_parser/integer_declaration") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 1 end")
          type_decls = find_nodes_by_rule(ast, "type_decl")
          expect(type_decls.length).to_be_greater_than_or_equal(1)
          expect(collect_tokens(ast).any? { |t| t.value == "integer" }).to_be_truthy
        end
      end

      suite.add("algol_parser/real_declaration") do |_ctx|
        Matchers.verify do
          ast = parse("begin real r; r := 3.14 end")
          expect(collect_tokens(ast).any? { |t| t.value == "real" }).to_be_truthy
        end
      end

      suite.add("algol_parser/boolean_declaration") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean flag; flag := true end")
          expect(collect_tokens(ast).any? { |t| t.value == "boolean" }).to_be_truthy
        end
      end

      suite.add("algol_parser/multiple_variable_declaration") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x, y, z; x := 1 end")
          type_decls = find_nodes_by_rule(ast, "type_decl")
          expect(type_decls.length).to_be_greater_than_or_equal(1)

          ident_values = collect_tokens(ast).select { |t| t.type == IDENT_TYPE }.map(&:value)
          expect(ident_values).to_contain("x")
          expect(ident_values).to_contain("y")
          expect(ident_values).to_contain("z")
        end
      end

      suite.add("algol_parser/multiple_declarations") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; real r; x := 1 end")
          type_decls = find_nodes_by_rule(ast, "type_decl")
          expect(type_decls).to_have_length(2)
        end
      end

      # ------------------------------------------------------------------
      # Assignment statement
      # ------------------------------------------------------------------

      suite.add("algol_parser/simple_assignment") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 42 end")
          assign_nodes = find_nodes_by_rule(ast, "assign_stmt")
          expect(assign_nodes.length).to_be_greater_than_or_equal(1)

          assign_token = collect_tokens(ast).find { |t| t.type == ASSIGN_TYPE }
          expect(assign_token).not.to_be_nil
          expect(assign_token.value).to_equal(":=")
        end
      end

      suite.add("algol_parser/assignment_value") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 42 end")
          int_token = collect_tokens(ast).find { |t| t.type == INTEGER_LIT_TYPE && t.value == "42" }
          expect(int_token).not.to_be_nil
        end
      end

      suite.add("algol_parser/assignment_real_value") do |_ctx|
        Matchers.verify do
          ast = parse("begin real r; r := 3.14 end")
          real_token = collect_tokens(ast).find { |t| t.type == REAL_LIT_TYPE }
          expect(real_token).not.to_be_nil
          expect(real_token.value).to_equal("3.14")
        end
      end

      # ------------------------------------------------------------------
      # Arithmetic expressions
      # ------------------------------------------------------------------

      suite.add("algol_parser/addition_expression") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 1 + 2 end")
          expect(ast.rule_name).to_equal("program")
          plus_token = collect_tokens(ast).find { |t| t.value == "+" }
          expect(plus_token).not.to_be_nil
        end
      end

      suite.add("algol_parser/multiplication_expression") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 2 * 3 end")
          star_token = collect_tokens(ast).find { |t| t.value == "*" }
          expect(star_token).not.to_be_nil
        end
      end

      suite.add("algol_parser/complex_arithmetic") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 1 + 2 * 3 end")
          values = collect_tokens(ast).map(&:value)
          expect(values).to_contain("+")
          expect(values).to_contain("*")
          expect(values).to_contain("1")
          expect(values).to_contain("2")
          expect(values).to_contain("3")
        end
      end

      suite.add("algol_parser/parenthesized_expression") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := (1 + 2) * 3 end")
          all_tokens = collect_tokens(ast)
          expect(all_tokens.any? { |t| t.value == "(" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == ")" }).to_be_truthy
        end
      end

      suite.add("algol_parser/exponentiation_expression") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 2 ** 3 end")
          expect(collect_tokens(ast).any? { |t| t.value == "**" }).to_be_truthy
        end
      end

      suite.add("algol_parser/caret_exponentiation") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 2 ^ 3 end")
          expect(collect_tokens(ast).any? { |t| t.value == "^" }).to_be_truthy
        end
      end

      suite.add("algol_parser/div_expression") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 10 div 3 end")
          expect(collect_tokens(ast).any? { |t| t.value == "div" }).to_be_truthy
        end
      end

      suite.add("algol_parser/mod_expression") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 10 mod 3 end")
          expect(collect_tokens(ast).any? { |t| t.value == "mod" }).to_be_truthy
        end
      end

      suite.add("algol_parser/unary_minus") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := -42 end")
          all_tokens = collect_tokens(ast)
          expect(all_tokens.any? { |t| t.value == "-" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == "42" }).to_be_truthy
        end
      end

      # ------------------------------------------------------------------
      # If/then/else conditional
      # ------------------------------------------------------------------

      suite.add("algol_parser/if_then") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; if x > 0 then x := 1 end")
          cond_nodes = find_nodes_by_rule(ast, "cond_stmt")
          expect(cond_nodes.length).to_be_greater_than_or_equal(1)

          all_tokens = collect_tokens(ast)
          expect(all_tokens.any? { |t| t.value == "if" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == "then" }).to_be_truthy
        end
      end

      suite.add("algol_parser/if_then_else") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; if x > 0 then x := 1 else x := 0 end")
          cond_nodes = find_nodes_by_rule(ast, "cond_stmt")
          expect(cond_nodes.length).to_be_greater_than_or_equal(1)
          expect(collect_tokens(ast).any? { |t| t.value == "else" }).to_be_truthy
        end
      end

      suite.add("algol_parser/if_then_else_values") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; if x > 0 then x := 1 else x := 0 end")
          int_values = collect_tokens(ast).select { |t| t.type == INTEGER_LIT_TYPE }.map(&:value)
          expect(int_values).to_contain("1")
          expect(int_values).to_contain("0")
        end
      end

      suite.add("algol_parser/conditional_with_leq") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; if x <= 10 then x := x + 1 end")
          expect(collect_tokens(ast).any? { |t| t.value == "<=" }).to_be_truthy
        end
      end

      suite.add("algol_parser/conditional_with_boolean_literal") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean flag; if true then flag := false end")
          all_tokens = collect_tokens(ast)
          expect(all_tokens.any? { |t| t.value == "true" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == "false" }).to_be_truthy
        end
      end

      # ------------------------------------------------------------------
      # For loop
      # ------------------------------------------------------------------

      suite.add("algol_parser/for_loop_step_until") do |_ctx|
        Matchers.verify do
          source = "begin integer i; integer s; s := 0; for i := 1 step 1 until 10 do s := s + i end"
          ast = parse(source)
          for_nodes = find_nodes_by_rule(ast, "for_stmt")
          expect(for_nodes.length).to_be_greater_than_or_equal(1)

          all_tokens = collect_tokens(ast)
          expect(all_tokens.any? { |t| t.value == "for" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == "step" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == "until" }).to_be_truthy
          expect(all_tokens.any? { |t| t.value == "do" }).to_be_truthy
        end
      end

      suite.add("algol_parser/for_loop_loop_variable") do |_ctx|
        Matchers.verify do
          source = "begin integer i; integer s; s := 0; for i := 1 step 1 until 5 do s := s + i end"
          ast = parse(source)
          ident_tokens = collect_tokens(ast).select { |t| t.type == IDENT_TYPE }.map(&:value)
          expect(ident_tokens).to_contain("i")
        end
      end

      suite.add("algol_parser/for_loop_with_do_body") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer i; for i := 1 step 1 until 3 do i := i + 1 end")
          for_nodes = find_nodes_by_rule(ast, "for_stmt")
          expect(for_nodes).to_have_length(1)
        end
      end

      # ------------------------------------------------------------------
      # Procedure call
      # ------------------------------------------------------------------

      suite.add("algol_parser/procedure_call_no_args") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 0; print end")
          ident_tokens = collect_tokens(ast).select { |t| t.type == IDENT_TYPE }.map(&:value)
          expect(ident_tokens).to_contain("print")
        end
      end

      suite.add("algol_parser/procedure_call_with_args") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 0; write(x) end")
          ident_tokens = collect_tokens(ast).select { |t| t.type == IDENT_TYPE }.map(&:value)
          expect(ident_tokens).to_contain("write")
          expect(ident_tokens).to_contain("x")
        end
      end

      suite.add("algol_parser/procedure_call_multiple_args") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; integer y; x := 1; y := 2; max(x, y) end")
          ident_tokens = collect_tokens(ast).select { |t| t.type == IDENT_TYPE }.map(&:value)
          expect(ident_tokens).to_contain("max")
        end
      end

      # ------------------------------------------------------------------
      # Boolean expressions
      # ------------------------------------------------------------------

      suite.add("algol_parser/boolean_and") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean flag; flag := true and false end")
          expect(collect_tokens(ast).any? { |t| t.value == "and" }).to_be_truthy
        end
      end

      suite.add("algol_parser/boolean_or") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean flag; flag := true or false end")
          expect(collect_tokens(ast).any? { |t| t.value == "or" }).to_be_truthy
        end
      end

      suite.add("algol_parser/boolean_not") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean flag; flag := not true end")
          expect(collect_tokens(ast).any? { |t| t.value == "not" }).to_be_truthy
        end
      end

      suite.add("algol_parser/boolean_impl") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean a; boolean b; boolean c; c := a impl b end")
          expect(collect_tokens(ast).any? { |t| t.value == "impl" }).to_be_truthy
        end
      end

      suite.add("algol_parser/boolean_eqv") do |_ctx|
        Matchers.verify do
          ast = parse("begin boolean a; boolean b; boolean c; c := a eqv b end")
          expect(collect_tokens(ast).any? { |t| t.value == "eqv" }).to_be_truthy
        end
      end

      # ------------------------------------------------------------------
      # Compound statement
      # ------------------------------------------------------------------

      suite.add("algol_parser/compound_statement") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; if true then begin x := 1 end end")
          compound_nodes = find_nodes_by_rule(ast, "compound_stmt")
          expect(compound_nodes.length).to_be_greater_than_or_equal(1)
        end
      end

      # ------------------------------------------------------------------
      # Multiple statements in a block
      # ------------------------------------------------------------------

      suite.add("algol_parser/multiple_statements") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; integer y; x := 1; y := 2 end")
          assign_nodes = find_nodes_by_rule(ast, "assign_stmt")
          expect(assign_nodes).to_have_length(2)
        end
      end

      suite.add("algol_parser/three_statements") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; integer y; integer z; x := 1; y := 2; z := x + y end")
          assign_nodes = find_nodes_by_rule(ast, "assign_stmt")
          expect(assign_nodes).to_have_length(3)
        end
      end

      # ------------------------------------------------------------------
      # Realistic ALGOL 60 programs
      # ------------------------------------------------------------------

      suite.add("algol_parser/factorial_style_loop") do |_ctx|
        Matchers.verify do
          source = <<~ALGOL
            begin
              integer n;
              integer fact;
              n := 5;
              fact := 1;
              for n := 1 step 1 until 5 do
                fact := fact * n
            end
          ALGOL
          ast = parse(source)
          expect(ast.rule_name).to_equal("program")

          for_nodes = find_nodes_by_rule(ast, "for_stmt")
          expect(for_nodes).to_have_length(1)

          assign_nodes = find_nodes_by_rule(ast, "assign_stmt")
          expect(assign_nodes.length).to_be_greater_than_or_equal(2)
        end
      end

      suite.add("algol_parser/conditional_chain") do |_ctx|
        Matchers.verify do
          source = "begin integer x; integer y; if x > 0 then y := 1 else if x < 0 then y := -1 else y := 0 end"
          ast = parse(source)
          cond_nodes = find_nodes_by_rule(ast, "cond_stmt")
          expect(cond_nodes.length).to_be_greater_than_or_equal(2)
        end
      end

      suite.add("algol_parser/nested_block") do |_ctx|
        Matchers.verify do
          source = "begin integer x; x := 1; begin integer y; y := 2 end end"
          ast = parse(source)
          block_nodes = find_nodes_by_rule(ast, "block")
          expect(block_nodes.length).to_be_greater_than_or_equal(2)
        end
      end

      # ------------------------------------------------------------------
      # Grammar path resolution & root rule
      # ------------------------------------------------------------------

      suite.add("algol_parser/grammar_path_exists") do |_ctx|
        Matchers.verify do
          expect(File.exist?(CodingAdventures::AlgolParser::ALGOL_GRAMMAR_PATH)).to_be_truthy
        end
      end

      suite.add("algol_parser/root_is_program") do |_ctx|
        Matchers.verify do
          ast = parse("begin integer x; x := 1 end")
          expect(ast.rule_name).to_equal("program")
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::AlgolParserTests.build_suite, ARGV))
