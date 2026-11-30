// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
//
// Boundary-Contract:
// - Owns:
//   - Closed source-backed constant propagation across automatic C locals.
// - Must-Not:
//   - Emulate dynamic guest state or discard unrecognized C side effects.
// - Allows:
//   - Inputs: checked u32 unsigned writes and closed source-proven branches.
//   - Outputs: one source-derived typed byte and a normative guest output.
//   - Side effects: none during compilation.
// - Split-When:
//   - Symbolic local-state and control-flow IR supersede constant propagation.
// - Merge-When:
//   - A general source-to-typed-SSA projection replaces this bounded path.
// - Summary:
//   - Reconcile distinct canonical Clang symbols before folding arithmetic.
// - Description:
//   - Reject aliases, unknown effects, dynamic loops and excess statements.
// - Usage:
//   - Invoked after the original single-local proof fails.
// - Defaults:
//   - At least two independently declared locals are required.

//! Source-backed constant propagation with bounded conditional selection.

use std::mem::take;

use super::local_initialized_output::{
    assigned_local_reference, clean, correct_node, emit_verified_local_bytes,
    literal_u32, span_within, typed_operator,
};
use super::{Artifact, FrontendJsonError, Node, StorageDuration};

const MAX_LOCALS: usize = 8;
const MAX_STATIC_SWITCH_CASES: usize = 8;
const MAX_STATIC_SWITCH_DEPTH: u8 = 2;
const MAX_SWITCH_ARM_OUTPUTS: usize = 2;
const MAX_WRITES: usize = 16;
const MAX_STATIC_LOOP_ITERATIONS: u8 = 12;
const MAX_STATIC_WHILE_DO_DEPTH: u8 = 3;
const MAX_STATIC_FOR_EXTRA_GUARDS: usize = 2;
const MAX_NESTED_FOR_LOOPS: usize = 2;
const MAX_NESTED_LOOP_BLOCKS: usize = 4;
const MAX_NESTED_CONDITIONAL_DEPTH: u8 = 3;
// One nested skipped logical RHS includes signed comparisons and an
// unsigned division; keep source-expression replay explicitly finite.
const MAX_EXPRESSION_DEPTH: usize = 12;
// Bound the lexical prefix on an explicit source-proven `(int)` cast.
const MAX_EXPLICIT_CAST_PREFIX_BYTES: u32 = 16;

type CarriedEffects<'node> = Vec<(SwitchArmEffect<'node>, bool)>;
type CaseReplay<'node> = (&'node Node, u32, usize, usize, Option<u32>);
type AdditionalGuard<'node> = (usize, usize, &'node Node, &'node Node, bool);
type CaseGroup<'node> = (&'node Node, u32, bool);
type DeclarationBinding<'node> = (&'node str, &'node str, u32, u32, u32);
type DoBody<'node> = (&'node Node, bool, u32);
type Initializer<'node> = (Option<u32>, &'node Node);
type OutputEffects<'node> = (u32, Vec<OutputCall<'node>>);
type ResolvedDefault<'node> = (Option<SwitchArmEffect<'node>>, u32);
type SwitchTail<'node> = (SwitchArmEffect<'node>, Option<u32>);

enum AssignmentOperator<'operator> {
    Compound(&'operator str),
    Plain,
}

#[derive(Clone)]
struct Local<'node> {
    declaration: &'node Node,
    name: &'node str,
    source: &'node Node,
    symbol: &'node str,
    // C unsigned locals retain all 32 bits; only guest output and bounded
    // induction counters have narrower admission requirements.
    value: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoopExit {
    Break,
    Continue,
    Return,
}

struct Flow<'node> {
    do_depth: u8,
    locals: Vec<Local<'node>>,
    loop_counters: Vec<&'node str>,
    loop_exit: Option<LoopExit>,
    nodes: &'node [Node],
    outputs: Vec<OutputCall<'node>>,
    position: usize,
    return_node: Option<&'node Node>,
    source_authenticated: bool,
    switch_depth: u8,
    while_depth: u8,
}

#[derive(Clone, Copy)]
struct OutputCall<'node> {
    byte: u8,
    call: &'node Node,
    source: &'node Node,
}

/// One proven switch arm, including only the local state produced by that arm.
/// Unselected writes must not leak into a later case or its default.
#[derive(Clone)]
struct SwitchArmEffect<'node> {
    begin_line: u32,
    end: u32,
    locals: Vec<Local<'node>>,
    loop_exit: Option<LoopExit>,
    outputs: Vec<OutputCall<'node>>,
}

/// Independent switch entry and all bounded carried fallthrough states.
struct SwitchReplay<'node> {
    case_values: Vec<u32>,
    grouped_default_effect: Option<SwitchArmEffect<'node>>,
    middle_default_effect: Option<SwitchArmEffect<'node>>,
    pending_fallthrough: CarriedEffects<'node>,
    previous_arm_end: u32,
    selected: u32,
    selected_effect: Option<SwitchArmEffect<'node>>,
    starting_locals: Vec<Local<'node>>,
}

impl<'node> SwitchReplay<'node> {
    const fn new(
        selected: u32,
        scope: &Node,
        starting_locals: Vec<Local<'node>>,
    ) -> Self {
        Self {
            case_values: Vec::new(),
            grouped_default_effect: None,
            middle_default_effect: None,
            pending_fallthrough: Vec::new(),
            previous_arm_end: scope.span.begin.byte,
            selected,
            selected_effect: None,
            starting_locals,
        }
    }
}

impl<'node> Flow<'node> {
    fn assignment(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<(u32, &'node Node)> {
        let next = self.peek()?;
        let kind = next.kind.as_str();
        let operator = next.operation.as_deref()?;
        let compound_operation = assignment_operator(kind, operator)?;
        let assignment = self.take(body.id, kind)?;
        if !typed_operator(assignment, operator)
            || !span_within(&body.span, &assignment.span)
            || previous_end > assignment.span.begin.byte
        {
            return None;
        }
        let left =
            self.take(assignment.id, "declaration-reference-expression")?;
        let destination = self.assignment_destination(assignment, left)?;
        let (rhs, value_source) = self.expression(assignment.id, 0)?;
        let value = if let AssignmentOperator::Compound(operation) =
            compound_operation
        {
            // The C compound assignment reads the old unsigned value and
            // stores the checked result exactly once. Source preflight
            // proves the operator including its trivia; JSON-only callers
            // still require the canonical same-line gap.
            if !self.source_authenticated {
                compound_assignment_gap(left, value_source, operator)?;
            }
            checked_u32_binary(
                operation,
                self.locals.get(destination)?.value?,
                rhs,
            )?
        } else {
            rhs
        };
        if !span_within(&assignment.span, &value_source.span)
            || left.span.end.byte >= value_source.span.begin.byte
            || value_source.span.end != assignment.span.end
        {
            return None;
        }
        let local = self.locals.get_mut(destination)?;
        local.value = Some(value);
        local.source = value_source;
        Some((assignment.span.end.byte, value_source))
    }

    // Only the innermost active declaration of this source name can
    // receive a C write. A forged symbol cannot bypass shadowing.
    fn assignment_destination(
        &self,
        assignment: &Node,
        left: &Node,
    ) -> Option<usize> {
        let symbol = left.reference.as_deref()?;
        let (name, _) = symbol.rsplit_once('@')?;
        let destination =
            self.locals.iter().rposition(|local| local.name == name)?;
        if self.locals.get(destination)?.symbol != symbol
            || self.loop_counters.contains(&symbol)
            || !source_name_span(left, name)
            || !assigned_local_reference(left, symbol)
            || !span_within(&assignment.span, &left.span)
            || assignment.span.begin != left.span.begin
        {
            return None;
        }
        Some(destination)
    }

    /// Prove both operands of a pure, checked `u32` binary operator.
    fn binary_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        let expression = self.take(parent, "binary-expression")?;
        let operation = expression.operation.as_deref()?;
        if !typed_operator(expression, operation) {
            return None;
        }
        let child_depth = depth.checked_add(1)?;
        let (left_value, left) = self.expression(expression.id, child_depth)?;
        let (right_value, right) =
            self.expression(expression.id, child_depth)?;
        if !ordered_binary_spans(expression, left, right) {
            return None;
        }
        let value = checked_u32_binary(operation, left_value, right_value)?;
        Some((value, expression))
    }

    fn bounded_arm_outputs(
        &mut self,
        output_count: usize,
    ) -> Option<Vec<OutputCall<'node>>> {
        let outputs = self.outputs.split_off(output_count);
        (outputs.len() <= MAX_SWITCH_ARM_OUTPUTS).then_some(outputs)
    }

    /// Prove ordered effects in either braced C arm, including its local
    /// declarations. Branch-local names die at scope exit, while enclosing
    /// writes and output effects survive only for the selected arm.
    fn branch_effects(&mut self, body: &Node, depth: u8) -> Option<()> {
        self.branch_effects_depth(body, (depth, 0))
    }

    fn branch_effects_depth(
        &mut self,
        body: &Node,
        depth: (u8, usize),
    ) -> Option<()> {
        let conditional_depth = depth.0;
        let outer_len = self.locals.len();
        let mut last_end = body.span.begin.byte;
        let mut effects = 0;
        while let Some(node) = self.peek() {
            if node.span.begin.byte >= body.span.end.byte {
                break;
            }
            let expected_parent = body.id;
            if node.parent != expected_parent
                || effects >= MAX_WRITES
                || self.loop_exit.is_some()
            {
                return None;
            }
            last_end = match node.kind.as_str() {
                "declaration-statement" => self.declaration(body, last_end)?.0,
                "binary-expression" | "compound-assignment-expression" => {
                    self.sequenced_writes(body, last_end, 0)?.0
                },
                "unary-expression" => self.standalone_step(body, last_end)?,
                // Both conditional branches are independently re-admitted;
                // only the chosen switch's local writes and output escape.
                "switch-statement" => self.static_switch(body, last_end)?,
                "break-statement" | "continue-statement" => {
                    self.loop_exit_statement(body, last_end)?
                },
                "return-statement" => self.return_statement(body, last_end)?,
                "if-statement" => self.conditional(
                    body,
                    last_end,
                    conditional_depth.checked_add(1)?,
                )?,
                "compound-statement" => {
                    self.scoped_branch_effects(body, last_end, depth)?
                },
                "call-expression" => {
                    let output = checked_call(self, body, last_end)?;
                    self.outputs.push(output);
                    output.call.span.end.byte
                },
                _ => return None,
            };
            effects = effects.checked_add(1)?;
        }
        if effects == 0 || last_end >= body.span.end.byte {
            return None;
        }
        self.locals.truncate(outer_len);
        Some(())
    }

    /// Prove unsigned unary operators over one complete expression subtree.
    /// C negation wraps modulo 2^32, just as unsigned binary subtraction.
    /// The newly admitted `+` and `-` require an adjacent parenthesized
    /// operand; unparenthesized `~next` cannot be forged into a new sign.
    /// This is a deliberately bounded source topology, not C token parsing.
    fn complement_or_sign_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        let unary = self.take(parent, "unary-expression")?;
        let operation = unary.operation.as_deref()?;
        let (value, operand) =
            self.expression(unary.id, depth.checked_add(1)?)?;
        if !checked_unsigned_unary_span(unary, operand) {
            return None;
        }
        Some((
            match operation {
                "~" => !value,
                "+" => value,
                "-" => value.wrapping_neg(),
                _ => return None,
            },
            unary,
        ))
    }

    /// Prove a pure C Boolean tree, including negated comparisons.
    /// Both operands are source-proven, but a skipped right operand
    /// must not evaluate C arithmetic that would be undefined.
    fn condition(&mut self, statement: &Node) -> Option<(bool, &'node Node)> {
        let (selected, expression) =
            self.condition_expression(statement.id, 0)?;
        span_within(&statement.span, &expression.span)
            .then_some((selected, expression))
    }

    fn condition_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(bool, &'node Node)> {
        if depth > MAX_EXPRESSION_DEPTH {
            return None;
        }
        // C conditions test whether a scalar is zero, not just the result
        // of an explicit comparison. Admit only a complete source-proven
        // unsigned expression; the ordinary walker rejects side effects,
        // unsupported casts and undefined operations in every subtree.
        if self.peek()?.type_name.as_deref() == Some("u32") {
            let (value, expression) = self.expression(parent, depth)?;
            return Some((value != 0, expression));
        }
        if self.peek()?.kind == "parenthesized-expression" {
            return self.grouped_condition(parent, depth);
        }
        if self.peek()?.kind == "unary-expression" {
            return self.negated_condition(parent, depth);
        }
        if self.peek()?.kind == "cast-expression" {
            return self.signed_boolean_cast(parent, depth);
        }
        let comparison = self.take(parent, "binary-expression")?;
        if matches!(comparison.operation.as_deref(), Some("&&" | "||")) {
            return self.logical_condition(comparison, depth);
        }
        self.unsigned_comparison(comparison)
    }

    /// Prove ordered effects in both arms against the same incoming state.
    /// Commit only selected writes and guest output effects.
    fn conditional(
        &mut self,
        body: &Node,
        previous_end: u32,
        depth: u8,
    ) -> Option<u32> {
        let statement = self.take(body.id, "if-statement")?;
        if depth > MAX_NESTED_CONDITIONAL_DEPTH
            || !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
        {
            return None;
        }
        let (take_then, condition) = self.condition(statement)?;
        let starting = self.locals.clone();
        let starting_exit = self.loop_exit;
        let starting_return = self.return_node;
        let output_count = self.outputs.len();
        let then_node = self.peek()?;
        let then_end =
            self.conditional_arm(statement, (condition, 2), depth)?;
        let then_state = self.locals.clone();
        let then_exit = self.loop_exit;
        let then_return = self.return_node;
        let then_outputs = self.outputs.get(output_count..)?.to_vec();
        self.locals = starting;
        self.loop_exit = starting_exit;
        self.return_node = starting_return;
        self.outputs.truncate(output_count);
        // Without an else, both braced bodies and direct calls end at the
        // Clang if span. A following sibling cannot be swallowed into it.
        if then_end == statement.span.end.byte {
            if self
                .peek()
                .is_some_and(|node| node.span.begin.byte < then_end)
            {
                return None;
            }
        } else {
            self.conditional_else(statement, (then_node, then_end), depth)?;
        }
        if take_then {
            self.locals = then_state;
            self.loop_exit = then_exit;
            self.return_node = then_return;
            self.outputs.truncate(output_count);
            self.outputs.extend(then_outputs);
        }
        Some(statement.span.end.byte)
    }

    /// Admit a braced scope or one direct checked effect as a C branch arm.
    /// Unbraced calls and unsigned assignments have no declaration scope;
    /// both alternatives still receive independent state/output proof.
    fn conditional_arm(
        &mut self,
        statement: &Node,
        (previous, opening_gap): (&Node, u32),
        depth: u8,
    ) -> Option<u32> {
        let previous_end = previous.span.end.byte;
        let arm = self.peek()?;
        if arm.parent != statement.id
            || !span_within(&statement.span, &arm.span)
            || previous_end >= arm.span.begin.byte
        {
            return None;
        }
        match arm.kind.as_str() {
            "compound-statement" => {
                let scope = self.take(statement.id, "compound-statement")?;
                if !clean(scope)
                    || (scope.span.end.byte == statement.span.end.byte
                        && scope.span.end != statement.span.end)
                    || !self.conditional_braced_gap(
                        scope,
                        previous,
                        opening_gap,
                    )
                {
                    return None;
                }
                self.branch_effects(scope, depth)?;
                Some(scope.span.end.byte)
            },
            "while-statement" | "do-statement" => {
                conditional_loop_arm_gap(
                    statement,
                    arm,
                    previous,
                    opening_gap,
                )?;
                if arm.kind == "do-statement" {
                    self.static_do_while(statement, previous_end)
                } else {
                    self.static_while(statement, previous_end)
                }
            },
            "call-expression" => {
                let output = checked_call(self, statement, previous_end)?;
                let end = output.call.span.end.byte;
                self.outputs.push(output);
                Some(end)
            },
            "binary-expression" | "compound-assignment-expression" => {
                // An unbraced arm is exactly one C expression statement.
                // Its comma tree may sequence bounded unsigned local writes,
                // but never a call, read-only operand or hidden side effect.
                Some(self.sequenced_writes(statement, previous_end, 0)?.0)
            },
            "break-statement" | "continue-statement" => {
                self.loop_exit_statement(statement, previous_end)
            },
            _ => None,
        }
    }

    fn conditional_braced_gap(
        &self,
        scope: &Node,
        previous: &Node,
        opening_gap: u32,
    ) -> bool {
        // A direct loop-exit span omits its semicolon. Only authenticated
        // source can prove the `; else {` gap, including intervening trivia.
        if opening_gap == 6
            && matches!(
                previous.kind.as_str(),
                "break-statement" | "continue-statement"
            )
        {
            return self.source_authenticated;
        }
        // Otherwise pin both byte and column geometry.
        previous.span.end.line == scope.span.begin.line
            && scope.span.begin.byte.checked_sub(previous.span.end.byte)
                == Some(opening_gap)
            && scope
                .span
                .begin
                .column
                .checked_sub(previous.span.end.column)
                == Some(opening_gap)
    }

    fn conditional_else(
        &mut self,
        statement: &Node,
        (then_node, then_end): (&Node, u32),
        depth: u8,
    ) -> Option<()> {
        // Clang represents `else if` as an if-statement directly parented
        // to the preceding if, not as a synthetic compound else body.
        // Reprove the entire nested chain against the same incoming state
        // before choosing either arm; no speculative effects may escape.
        let else_arm = self.peek()?;
        if then_end >= else_arm.span.begin.byte {
            return None;
        }
        match else_arm.kind.as_str() {
            "compound-statement"
            | "while-statement"
            | "do-statement"
            | "call-expression"
            | "binary-expression"
            | "compound-assignment-expression" => {
                let end =
                    self.conditional_arm(statement, (then_node, 6), depth)?;
                if end != statement.span.end.byte {
                    return None;
                }
            },
            "if-statement" => {
                let statement_id = statement.id;
                if else_arm.parent != statement_id
                    || else_arm.span.end.byte != statement.span.end.byte
                {
                    return None;
                }
                let end = self.conditional(
                    statement,
                    then_end,
                    depth.checked_add(1)?,
                )?;
                if end != statement.span.end.byte {
                    return None;
                }
            },
            _ => return None,
        }
        Some(())
    }

    /// Prove a source-ordered conditional, including the unselected pure arm.
    fn conditional_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        let conditional = self.take(parent, "conditional-expression")?;
        if !bare_typed_node(conditional)
            || conditional.type_name.as_deref() != Some("u32")
        {
            return None;
        }
        let child_depth = depth.checked_add(1)?;
        let (take_then, condition) =
            self.condition_expression(conditional.id, child_depth)?;
        let (then_value, then_expression) = if take_then {
            let (value, expression) =
                self.expression(conditional.id, child_depth)?;
            (Some(value), expression)
        } else {
            (
                None,
                self.unselected_expression(conditional.id, child_depth)?,
            )
        };
        let (else_value, else_expression) = if take_then {
            (
                None,
                self.unselected_expression(conditional.id, child_depth)?,
            )
        } else {
            let (value, expression) =
                self.expression(conditional.id, child_depth)?;
            (Some(value), expression)
        };
        if !ordered_ternary_spans(
            conditional,
            condition,
            then_expression,
            else_expression,
        ) {
            return None;
        }
        Some((
            if take_then {
                then_value?
            } else {
                else_value?
            },
            conditional,
        ))
    }

    /// Prove one source-ordered declaration list; later initializers may read
    /// earlier initialized names but not later or uninitialized names.
    fn declaration(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<(u32, &'node Node)> {
        let statement = self.take(body.id, "declaration-statement")?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
        {
            return None;
        }
        let mut previous_variable: Option<&Node> = None;
        let mut first_name_start = None;
        let mut multiple_declarators = false;
        let mut last_source;
        loop {
            let variable = self.take(statement.id, "variable-declaration")?;
            let (name, symbol, name_start, name_end, name_width) =
                self.declaration_binding(body, statement, variable)?;
            // Pinned Clang shares the declaration's `unsigned ` prefix
            // across every declarator. Comma-separated names begin exactly
            // two source bytes after the previous declarator's end.
            if let Some(previous) = previous_variable {
                multiple_declarators = true;
                previous_declarator_gap(
                    previous, variable, statement, name_start,
                )?;
            } else {
                first_name_start = Some(name_start);
            }
            // A bare unsigned local stays indeterminate until its first
            // selected plain write. An initializer is proven in C order.
            let (value, source) = self.declaration_initializer(
                statement,
                variable,
                (name_start, name_end, name_width),
            )?;
            self.locals.push(Local {
                declaration: variable,
                name,
                source,
                symbol,
                value,
            });
            previous_variable = Some(variable);
            last_source = source;
            if self.peek().is_none_or(|node| node.parent != statement.id) {
                break;
            }
        }
        let last = previous_variable?;
        // A valid C declaration closes with exactly one semicolon. For
        // multi-declarations also pin the shared first `unsigned ` prefix.
        if (multiple_declarators || last_source.kind == "variable-declaration")
            && (last.span.end.byte.checked_add(1)
                != Some(statement.span.end.byte)
                || last.span.end.column.checked_add(1)
                    != Some(statement.span.end.column)
                || last.span.end.line != statement.span.end.line
                || first_name_start != statement.span.begin.byte.checked_add(9))
        {
            return None;
        }
        Some((statement.span.end.byte, last_source))
    }

    fn declaration_binding(
        &self,
        body: &Node,
        statement: &Node,
        variable: &'node Node,
    ) -> Option<DeclarationBinding<'node>> {
        let name = variable.name.as_deref()?;
        let symbol = variable.reference.as_deref()?;
        let (_, offset) = symbol.rsplit_once('@')?;
        let name_start = offset.parse::<u32>().ok()?;
        let name_width = u32::try_from(name.len()).ok()?;
        let name_end = name_start.checked_add(name_width)?;
        if self.locals.len() >= MAX_LOCALS
            || self.locals.iter().any(|local| {
                local.symbol == symbol
                    || (local.name == name
                        && span_within(&body.span, &local.declaration.span))
            })
            || variable.type_name.as_deref() != Some("u32")
            || variable.definition.as_deref() != Some("definition")
            || variable.linkage.as_deref() != Some("none")
            || variable.storage_class.as_deref() != Some("none")
            || !matches!(
                variable.storage_duration,
                Some(StorageDuration::Automatic)
            )
            || variable.inline_specified.is_some()
            || variable.operation.is_some()
            || variable.literal.is_some()
            || variable.constant_integer.is_some()
            || !symbol_location(variable, name, symbol)
            || !span_within(&statement.span, &variable.span)
            || statement.span.begin != variable.span.begin
        {
            return None;
        }
        Some((name, symbol, name_start, name_end, name_width))
    }

    fn declaration_initializer(
        &mut self,
        statement: &Node,
        variable: &'node Node,
        (name_start, name_end, name_width): (u32, u32, u32),
    ) -> Option<Initializer<'node>> {
        if self.peek().is_some_and(|node| node.parent == variable.id) {
            let (value, initializer) = self.expression(variable.id, 0)?;
            if !span_within(&variable.span, &initializer.span)
                || initializer.span.end.byte != variable.span.end.byte
                || initializer.span.begin.byte <= name_start
            {
                return None;
            }
            return Some((Some(value), initializer));
        }
        let start_column = name_start
            .checked_sub(statement.span.begin.byte)?
            .checked_add(statement.span.begin.column)?;
        if variable.span.begin.line != variable.span.end.line
            || name_end != variable.span.end.byte
            || name_width
                != variable.span.end.column.checked_sub(start_column)?
        {
            return None;
        }
        Some((None, variable))
    }

    fn do_body_node(
        &mut self,
        statement: &'node Node,
    ) -> Option<DoBody<'node>> {
        // Clang parents an unbraced control statement directly to
        // `do`, followed by the outer post-test condition.
        let direct = self.peek()?;
        let unbraced_control = matches!(
            direct.kind.as_str(),
            "if-statement"
                | "for-statement"
                | "while-statement"
                | "switch-statement"
        );
        let first_body_byte = direct.span.begin.byte;
        let direct_body_end = direct.span.end.byte;
        // Admit the new directly nested `while` only with the exact
        // canonical two-line `do` / `while` token geometry. Clang
        // ancestry alone does not authenticate source columns or bytes.
        let nested_while = direct.kind == "while-statement";
        if nested_while
            && (direct.span.begin.line
                != statement.span.begin.line.checked_add(1)?
                || direct.span.begin.column
                    != statement.span.begin.column.checked_add(4)?
                || direct
                    .span
                    .begin
                    .byte
                    .checked_sub(statement.span.begin.byte)
                    != Some(direct.span.begin.column.checked_add(2)?))
        {
            return None;
        }
        let loop_body = if unbraced_control {
            statement
        } else {
            self.take(statement.id, "compound-statement")?
        };
        if (!unbraced_control && !clean(loop_body))
            || !span_within(&statement.span, &loop_body.span)
            || statement.span.begin.byte >= first_body_byte
            || (unbraced_control
                && (self.peek()?.parent != statement.id
                    || direct_body_end >= statement.span.end.byte))
        {
            return None;
        }
        Some((loop_body, unbraced_control, direct_body_end))
    }

    fn do_condition(
        &mut self,
        statement: &'node Node,
        selected_exit: Option<LoopExit>,
    ) -> Option<(bool, &'node Node)> {
        // `break` and `return` skip the trailing C condition entirely;
        // authenticate its pure source subtree without executing it.
        // `continue` must evaluate it, including any undefined arithmetic.
        let (continue_loop, condition) = if matches!(
            selected_exit,
            Some(LoopExit::Break | LoopExit::Return)
        ) {
            (
                false,
                self.unselected_condition_expression(statement.id, 0)?,
            )
        } else {
            self.condition(statement)?
        };
        Some((continue_loop, condition))
    }

    fn do_condition_geometry(
        statement: &Node,
        condition: &Node,
        (loop_body, unbraced_control, direct_body_end): DoBody<'_>,
    ) -> Option<()> {
        // On a shared source line, body-to-condition byte and column
        // gaps must agree; forged brace offsets cannot change alone.
        if !span_within(&statement.span, &condition.span)
            || (if unbraced_control {
                direct_body_end
            } else {
                loop_body.span.end.byte
            }) >= condition.span.begin.byte
            || statement
                .span
                .end
                .byte
                .checked_sub(condition.span.end.byte)?
                != 1
            || statement.span.end.line != condition.span.end.line
            || statement
                .span
                .end
                .column
                .checked_sub(condition.span.end.column)?
                != 1
            || (!unbraced_control
                && loop_body.span.end.line == condition.span.begin.line
                && condition
                    .span
                    .begin
                    .byte
                    .checked_sub(loop_body.span.end.byte)
                    != condition
                        .span
                        .begin
                        .column
                        .checked_sub(loop_body.span.end.column))
        {
            return None;
        }
        Some(())
    }

    /// Evaluate checked `u32` temporaries; narrow only at local stores/output.
    /// Consume the complete exact Clang expression subtree, never a prefix.
    fn expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        if depth > MAX_EXPRESSION_DEPTH {
            return None;
        }
        let node = self.peek()?;
        match node.kind.as_str() {
            "integer-literal" => {
                let leaf = self.take(parent, "integer-literal")?;
                Some((literal_u32(leaf)?, leaf))
            },
            "parenthesized-expression" => {
                let grouped = self.take(parent, "parenthesized-expression")?;
                let (value, expression) =
                    self.expression(grouped.id, depth.checked_add(1)?)?;
                if !bare_typed_node(grouped)
                    || grouped.type_name.as_deref() != Some("u32")
                    || !span_within(&grouped.span, &expression.span)
                    || grouped.span.begin.byte >= expression.span.begin.byte
                    || expression.span.end.byte >= grouped.span.end.byte
                {
                    return None;
                }
                Some((value, grouped))
            },
            "cast-expression" => self.unsigned_cast(parent, depth),
            "conditional-expression" => {
                self.conditional_expression(parent, depth)
            },
            "unary-expression" => {
                self.complement_or_sign_expression(parent, depth)
            },
            "binary-expression" => self.binary_expression(parent, depth),
            _ => None,
        }
    }

    /// Prove grouping around a complete pure Boolean expression.
    fn grouped_condition(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(bool, &'node Node)> {
        let grouped = self.take(parent, "parenthesized-expression")?;
        let (value, expression) =
            self.condition_expression(grouped.id, depth.checked_add(1)?)?;
        if grouped.type_name.as_deref() != Some("i32")
            || grouped.type_name != expression.type_name
            || !bare_typed_node(grouped)
            || !span_within(&grouped.span, &expression.span)
            || grouped.span.begin.byte >= expression.span.begin.byte
            || expression.span.end.byte >= grouped.span.end.byte
        {
            return None;
        }
        Some((value, grouped))
    }

    fn logical_condition(
        &mut self,
        comparison: &'node Node,
        depth: usize,
    ) -> Option<(bool, &'node Node)> {
        // C logical operators accept unsigned scalar operands in
        // addition to int-valued Boolean comparisons. Admit the mixed
        // shape only: ordinary unsigned `==`/`!=` also have two u32
        // children and equal-width tokens, so forged normalized AST
        // operators must not reinterpret those comparisons as logic.
        let left_type = self.peek()?.type_name.as_deref()?;
        if !matches!(left_type, "u32" | "i32") {
            return None;
        }
        let (left_value, left) =
            self.condition_expression(comparison.id, depth.checked_add(1)?)?;
        let right_type = self.peek()?.type_name.as_deref()?;
        logical_operand_types(left_type, right_type)?;
        let evaluate_right =
            (comparison.operation.as_deref() == Some("&&")) == left_value;
        let (right_value, right) = if evaluate_right {
            let (value, expression) = self
                .condition_expression(comparison.id, depth.checked_add(1)?)?;
            (value, expression)
        } else {
            (
                left_value,
                self.unselected_condition_expression(
                    comparison.id,
                    depth.checked_add(1)?,
                )?,
            )
        };
        if !clean_i32_operator(comparison)
            || !ordered_binary_spans(comparison, left, right)
        {
            return None;
        }
        Some((right_value, comparison))
    }

    /// Replay a closed loop body with checked state and selected outputs.
    /// Each lexical inner declaration dies at the end of its iteration.
    fn loop_body(&mut self, body: &Node) -> Option<()> {
        self.loop_body_depth(body, 0)
    }

    /// Nested C braces preserve writes to enclosing locals, but names
    /// declared inside a brace cannot leak into the following statement.
    fn loop_body_depth(&mut self, body: &Node, depth: usize) -> Option<()> {
        let mut last_end = body.span.begin.byte;
        let mut writes = 0;
        let mut skipped_output = false;
        while let Some(node) = self.peek() {
            // A direct control effect is the whole unbraced `do` body.
            // The trailing condition is not another body effect.
            if node.span.begin.byte >= body.span.end.byte
                || (body.kind == "do-statement" && writes != 0)
            {
                break;
            }
            let expected_parent = body.id;
            if node.parent != expected_parent || writes >= MAX_WRITES {
                return None;
            }
            if self.loop_exit.is_some() {
                last_end = self.skipped_loop_output(
                    body,
                    node,
                    (last_end, skipped_output),
                )?;
                skipped_output = true;
                writes = writes.checked_add(1)?;
                continue;
            }
            last_end = self.loop_body_effect(body, node, (last_end, depth))?;
            writes = writes.checked_add(1)?;
        }
        // An unbraced `for` or `while` directly parents exactly one
        // proven control effect; its tail must fill the loop statement.
        // A braced scope instead ends after its final child.
        if matches!(body.kind.as_str(), "for-statement" | "while-statement") {
            (writes == 1 && last_end == body.span.end.byte).then_some(())
        } else if body.kind == "do-statement" {
            (writes == 1 && last_end < body.span.end.byte).then_some(())
        } else {
            (writes > 0 && last_end < body.span.end.byte).then_some(())
        }
    }

    fn loop_body_effect(
        &mut self,
        body: &Node,
        node: &Node,
        (last_end, depth): (u32, usize),
    ) -> Option<u32> {
        let end = match node.kind.as_str() {
            "declaration-statement" => self.declaration(body, last_end)?.0,
            "binary-expression" | "compound-assignment-expression" => {
                self.sequenced_writes(body, last_end, 0)?.0
            },
            "unary-expression" => self.standalone_step(body, last_end)?,
            "break-statement" | "continue-statement" => {
                self.loop_exit_statement(body, last_end)?
            },
            "return-statement" => self.return_statement(body, last_end)?,
            "if-statement" => self.conditional(body, last_end, 0)?,
            "switch-statement" => self.static_switch(body, last_end)?,
            "for-statement" => self.static_for(body, last_end)?,
            "while-statement" => self.static_while(body, last_end)?,
            "do-statement" => self.static_do_while(body, last_end)?,
            "compound-statement" => {
                self.scoped_lexical_body(body, last_end, depth)?
            },
            "call-expression" => {
                let output = checked_call(self, body, last_end)?;
                let end = output.call.span.end.byte;
                self.outputs.push(output);
                end
            },
            _ => return None,
        };
        Some(end)
    }

    /// Only an exact Clang keyword span may terminate a bounded loop body.
    /// A selected exit must be the last effect in its lexical block; dead
    /// suffixes are not silently discarded without a separate source proof.
    fn loop_exit_statement(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<u32> {
        let (kind, exit, width) = match self.peek()?.kind.as_str() {
            "break-statement" => ("break-statement", LoopExit::Break, 5),
            "continue-statement" => {
                ("continue-statement", LoopExit::Continue, 8)
            },
            _ => return None,
        };
        if (self.loop_counters.is_empty()
            && self.while_depth == 0
            && self.do_depth == 0)
            || self.loop_exit.is_some()
        {
            return None;
        }
        let statement = self.take(body.id, kind)?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
            || statement.span.begin.line != statement.span.end.line
            || statement
                .span
                .end
                .byte
                .checked_sub(statement.span.begin.byte)
                != Some(width)
            || statement
                .span
                .end
                .column
                .checked_sub(statement.span.begin.column)
                != Some(width)
        {
            return None;
        }
        self.loop_exit = Some(exit);
        Some(statement.span.end.byte)
    }

    /// Prove one pure `!` operand against its complete source-backed subtree.
    fn negated_condition(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(bool, &'node Node)> {
        let negation = self.take(parent, "unary-expression")?;
        let (value, operand) =
            self.condition_expression(negation.id, depth.checked_add(1)?)?;
        if negation.operation.as_deref() != Some("!")
            || !clean_i32_operator(negation)
            || !span_within(&negation.span, &operand.span)
            || negation.span.begin.byte >= operand.span.begin.byte
            || negation.span.end.byte != operand.span.end.byte
        {
            return None;
        }
        Some((!value, negation))
    }

    fn peek(&self) -> Option<&'node Node> {
        self.nodes.get(self.position)
    }

    fn referenced(&self, read: &Node) -> Option<(u32, &'node Node)> {
        let symbol = read.reference.as_deref()?;
        // Symbol identity alone is insufficient: the AST could falsely
        // bind an inner-source read to an active outer declaration.
        let (name, _) = symbol.rsplit_once('@')?;
        let local =
            self.locals.iter().rev().find(|local| local.name == name)?;
        if local.symbol != symbol {
            return None;
        }
        if !assigned_local_reference(read, symbol)
            || !source_name_span(read, local.name)
            || !symbol_location(local.declaration, local.name, symbol)
            || read.span.begin.byte < local.declaration.span.end.byte
        {
            return None;
        }
        Some((local.value?, local.source))
    }

    fn replay_additional_guards(
        &mut self,
        additional_guards: &mut [AdditionalGuard<'node>],
    ) -> Option<()> {
        for (guard_start, end, operator, source, selected) in additional_guards
        {
            self.position = *guard_start;
            let (active, replayed) =
                self.condition_expression(operator.id, 0)?;
            if self.position != *end || replayed.span != source.span {
                return None;
            }
            *selected = active;
        }
        Some(())
    }

    fn replay_for_bound(
        &mut self,
        comparison: &Node,
        bound_node: &Node,
        (start, end): (usize, usize),
    ) -> Option<u8> {
        self.position = start;
        let (next_bound, next_node) = self.expression(comparison.id, 0)?;
        if self.position != end || next_node.span != bound_node.span {
            return None;
        }
        u8::try_from(next_bound).ok()
    }

    /// A source-proven void return exits the whole function, not just the
    /// innermost loop. Its selected effect is carried through every replay.
    fn return_statement(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<u32> {
        if self.loop_exit.is_some() || self.return_node.is_some() {
            return None;
        }
        let statement = self.take(body.id, "return-statement")?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
            || statement.span.begin.line != statement.span.end.line
            || statement
                .span
                .end
                .byte
                .checked_sub(statement.span.begin.byte)
                != Some(6)
            || statement
                .span
                .end
                .column
                .checked_sub(statement.span.begin.column)
                != Some(6)
        {
            return None;
        }
        self.return_node = Some(statement);
        self.loop_exit = Some(LoopExit::Return);
        Some(statement.span.end.byte)
    }

    fn scoped_branch_effects(
        &mut self,
        body: &Node,
        previous_end: u32,
        depth: (u8, usize),
    ) -> Option<u32> {
        let (conditional_depth, scope_depth) = depth;
        let scope = self.take(body.id, "compound-statement")?;
        if scope_depth >= MAX_NESTED_LOOP_BLOCKS
            || !clean(scope)
            || !span_within(&body.span, &scope.span)
            || previous_end > scope.span.begin.byte
            || scope.span.begin.byte >= scope.span.end.byte
            || scope.span.end.byte >= body.span.end.byte
        {
            return None;
        }
        self.branch_effects_depth(
            scope,
            (conditional_depth, scope_depth.checked_add(1)?),
        )?;
        Some(scope.span.end.byte)
    }

    /// Replay one lexical C block, preserving enclosing writes while
    /// discarding declarations whose lifetimes end at its closing brace.
    fn scoped_lexical_body(
        &mut self,
        body: &Node,
        previous_end: u32,
        depth: usize,
    ) -> Option<u32> {
        let scope = self.take(body.id, "compound-statement")?;
        if depth >= MAX_NESTED_LOOP_BLOCKS
            || !clean(scope)
            || !span_within(&body.span, &scope.span)
            || previous_end > scope.span.begin.byte
            || scope.span.begin.byte >= scope.span.end.byte
            || scope.span.end.byte >= body.span.end.byte
        {
            return None;
        }
        let outer_len = self.locals.len();
        self.loop_body_depth(scope, depth.checked_add(1)?)?;
        self.locals.truncate(outer_len);
        Some(scope.span.end.byte)
    }

    /// Replay a bounded C comma expression in its required left-to-right
    /// sequence order. Each child must itself be a checked unsigned write;
    /// a call, read-only expression or other side effect cannot disappear.
    fn sequenced_writes(
        &mut self,
        parent: &Node,
        previous_end: u32,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        if self.peek()?.operation.as_deref() != Some(",") {
            let assignment = self.peek()?;
            let (end, _) = self.assignment(parent, previous_end)?;
            return Some((end, assignment));
        }
        if depth >= 3 {
            return None;
        }
        let comma = self.take(parent.id, "binary-expression")?;
        if !typed_operator(comma, ",")
            || !span_within(&parent.span, &comma.span)
            || previous_end > comma.span.begin.byte
        {
            return None;
        }
        let child_depth = depth.checked_add(1)?;
        let (_, left) =
            self.sequenced_writes(comma, previous_end, child_depth)?;
        let (_, right) =
            self.sequenced_writes(comma, left.span.end.byte, child_depth)?;
        // Only the canonical same-line `, ` separator is in this proof.
        // Clang's complete, ordered children must cover the parent span.
        if !ordered_binary_spans(comma, left, right)
            || left.span.end.line != right.span.begin.line
            || right.span.begin.byte.checked_sub(left.span.end.byte) != Some(2)
            || right.span.begin.column.checked_sub(left.span.end.column)
                != Some(2)
        {
            return None;
        }
        Some((comma.span.end.byte, comma))
    }

    /// Prove skipped syntax on shadow state without publishing its effects.
    // Explicit same-width signed casts preserve a proven C Boolean's 0/1
    // value. Never treat a conversion of an arbitrary unsigned scalar as
    // a signed Boolean, and never trust a claimed evaluated constant.
    fn signed_boolean_cast(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(bool, &'node Node)> {
        if !self.source_authenticated {
            return None;
        }
        let cast = self.take(parent, "cast-expression")?;
        let (value, operand) =
            self.condition_expression(cast.id, depth.checked_add(1)?)?;
        signed_boolean_cast_shape(cast, operand).then_some((value, cast))
    }

    fn skip_loop_body(&mut self, loop_body: &Node) -> Option<()> {
        let starting_locals = self.locals.clone();
        let starting_outputs = self.outputs.len();
        let starting_return = self.return_node;
        self.loop_body(loop_body)?;
        self.locals = starting_locals;
        self.outputs.truncate(starting_outputs);
        self.loop_exit = None;
        self.return_node = starting_return;
        Some(())
    }

    fn skip_or_resume_body(
        &mut self,
        body: &Node,
        known_end: Option<usize>,
    ) -> Option<()> {
        if let Some(end) = known_end {
            self.position = end;
            return Some(());
        }
        self.skip_loop_body(body)
    }

    /// A selected continue or break skips one checked output, not arbitrary
    /// unknown statements. The output's subtree is authenticated, never
    /// emitted.
    fn skipped_loop_output(
        &mut self,
        body: &Node,
        node: &Node,
        (last_end, skipped_output): (u32, bool),
    ) -> Option<u32> {
        if !matches!(self.loop_exit, Some(LoopExit::Continue | LoopExit::Break))
            || skipped_output
            || body.kind != "compound-statement"
            || node.kind != "call-expression"
        {
            return None;
        }
        Some(checked_call(self, body, last_end)?.call.span.end.byte)
    }

    /// Admit discarded prefix/postfix unsigned steps on an active local.
    /// JSON-only callers retain contiguous spelling geometry. When source
    /// preflight has authenticated the exact operator and operand tokens,
    /// complete intervening C trivia is also permitted.
    fn standalone_step(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<u32> {
        let step = self.take(body.id, "unary-expression")?;
        let operation = step.operation.as_deref()?;
        if !matches!(operation, "++" | "--")
            || !typed_operator(step, operation)
            || !span_within(&body.span, &step.span)
            || previous_end > step.span.begin.byte
        {
            return None;
        }
        let read = self.take(step.id, "declaration-reference-expression")?;
        let symbol = read.reference.as_deref()?;
        let (name, _) = symbol.rsplit_once('@')?;
        let destination =
            self.locals.iter().rposition(|local| local.name == name)?;
        if self.locals.get(destination)?.symbol != symbol
            || self.loop_counters.contains(&symbol)
            || !assigned_local_reference(read, symbol)
            || !source_name_span(read, name)
            || !symbol_location(
                self.locals.get(destination)?.declaration,
                name,
                symbol,
            )
            || !standalone_step_span(step, read, self.source_authenticated)
        {
            return None;
        }
        let previous = self.locals.get(destination)?.value?;
        let updated = if operation == "++" {
            previous.wrapping_add(1)
        } else {
            previous.wrapping_sub(1)
        };
        let local = self.locals.get_mut(destination)?;
        local.value = Some(updated);
        local.source = step;
        Some(step.span.end.byte)
    }

    /// Prove C `do { ... } while (predicate);`: the body executes first,
    /// and its pure condition is evaluated against each updated state.
    /// Reject only after a complete source-backed bounded exit is witnessed.
    /// An enclosing for counter is protected from the inner body.
    fn static_do_while(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<u32> {
        let statement = self.take(body.id, "do-statement")?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
            || self.while_depth.checked_add(self.do_depth)?
                >= MAX_STATIC_WHILE_DO_DEPTH
        {
            return None;
        }
        let (loop_body, unbraced_control, direct_body_end) =
            self.do_body_node(statement)?;
        let body_start = self.position;
        let outer_len = self.locals.len();
        let mut body_end = None;
        let mut condition_end = None;
        self.do_depth = self.do_depth.checked_add(1)?;
        for _ in 0..MAX_STATIC_LOOP_ITERATIONS {
            self.position = body_start;
            self.loop_body(loop_body)?;
            if body_end.is_some_and(|end| self.position != end) {
                return None;
            }
            body_end = Some(self.position);
            // Braced declarations are not visible to the trailing test.
            self.locals.truncate(outer_len);
            let selected_exit = self.loop_exit.take();
            let (continue_loop, condition) =
                self.do_condition(statement, selected_exit)?;
            Self::do_condition_geometry(
                statement,
                condition,
                (loop_body, unbraced_control, direct_body_end),
            )?;
            if condition_end.is_some_and(|end| self.position != end) {
                return None;
            }
            condition_end = Some(self.position);
            if matches!(selected_exit, Some(LoopExit::Break | LoopExit::Return))
                || !continue_loop
            {
                self.loop_exit = (selected_exit == Some(LoopExit::Return))
                    .then_some(LoopExit::Return);
                self.do_depth = self.do_depth.checked_sub(1)?;
                return Some(statement.span.end.byte);
            }
        }
        None
    }

    /// Prove a bounded unsigned `for` induction in either direction
    /// and replay its source-checked body, or discard a zero-trip shadow.
    /// Neither the loop counter nor any other local may escape its C scope.
    #[expect(
        clippy::cognitive_complexity,
        reason = "bounded exact Clang loop proof"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "closed Clang for-loop proof"
    )]
    fn static_for(&mut self, body: &Node, previous_end: u32) -> Option<u32> {
        let statement = self.take(body.id, "for-statement")?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
            || self.loop_counters.len() >= MAX_NESTED_FOR_LOOPS
        {
            return None;
        }
        let outer_len = self.locals.len();
        let (declaration_end, _) =
            self.declaration(statement, statement.span.begin.byte)?;
        let counter = self.locals.get(outer_len)?;
        // The finite induction proof still admits only byte-range counters.
        let start = u8::try_from(counter.value?).ok()?;
        let symbol = counter.symbol;
        let (counter_name, _) = symbol.rsplit_once('@')?;
        // A scalar induction guard is true until the source-proven counter
        // reaches zero; only a direct protected-counter read is admissible.
        let scalar_guard = self.peek()?.kind == "cast-expression";
        let guard = self.take(
            statement.id,
            if scalar_guard {
                "cast-expression"
            } else {
                "binary-expression"
            },
        )?;
        // Peel a bounded left-associated chain of pure guards. The first
        // operand remains a proven induction comparison, but a pure `||`
        // may extend the loop beyond that bound. The twelve-trip ceiling
        // still refuses any source whose complete condition cannot stop.
        // Clang orders each right child after the left subtree.
        let mut logical_guards = Vec::new();
        let mut comparison = guard;
        while matches!(comparison.operation.as_deref(), Some("&&" | "||")) {
            // OR changes the termination condition without changing its
            // source geometry. Require the authenticated operator token.
            if logical_guards.len() >= MAX_STATIC_FOR_EXTRA_GUARDS
                || (comparison.operation.as_deref() == Some("||")
                    && !self.source_authenticated)
            {
                return None;
            }
            logical_guards.push(comparison);
            comparison = self.take(comparison.id, "binary-expression")?;
        }
        // C permits equivalent reversed induction conditions such as
        // `limit > i`. The induction read must still be the exact source
        // declaration, and the other operand remains a pure checked bound.
        // Inspect only the next Clang child and its direct reference before
        // consuming either operand; never infer order from source spelling.
        let counter_first = scalar_guard
            || self
                .nodes
                .get(self.position.checked_add(1)?)
                .is_some_and(|read| assigned_local_reference(read, symbol));
        let (load, read, bound_node, bound_start, bound_end, initial_bound) =
            if scalar_guard {
                let read =
                    self.take(guard.id, "declaration-reference-expression")?;
                // This virtual zero bound has no Clang operand to replay.
                (guard, read, guard, self.position, self.position, 0)
            } else if counter_first {
                let load = self.take(comparison.id, "cast-expression")?;
                let read =
                    self.take(load.id, "declaration-reference-expression")?;
                let bound_start = self.position;
                let (value, bound_node) = self.expression(comparison.id, 0)?;
                (load, read, bound_node, bound_start, self.position, value)
            } else {
                let bound_start = self.position;
                let (value, bound_node) = self.expression(comparison.id, 0)?;
                let bound_end = self.position;
                let load = self.take(comparison.id, "cast-expression")?;
                let read =
                    self.take(load.id, "declaration-reference-expression")?;
                (load, read, bound_node, bound_start, bound_end, value)
            };
        // Replay the same pure bound subtree after every body/increment;
        // cached source-local values cannot stand in for changing C locals.
        let mut bound = u8::try_from(initial_bound).ok()?;
        let mut additional_guards = Vec::new();
        let mut left = comparison;
        for operator in logical_guards.into_iter().rev() {
            let guard_start = self.position;
            let (active, right) = self.condition_expression(operator.id, 0)?;
            let guard_end = self.position;
            if !clean_i32_operator(operator)
                || !ordered_binary_spans(operator, left, right)
                || operator.span.begin != left.span.begin
                || operator.span.end != right.span.end
                || right.span.begin.byte.checked_sub(left.span.end.byte)
                    != Some(4)
                || right.span.begin.column.checked_sub(left.span.end.column)
                    != Some(4)
                || !span_within(&statement.span, &operator.span)
                || operator.span.begin.line != operator.span.end.line
                || right.span.begin.line != right.span.end.line
            {
                return None;
            }
            additional_guards.push((
                guard_start,
                guard_end,
                operator,
                right,
                active,
            ));
            left = operator;
        }
        let guard_proved = if scalar_guard {
            // Exact same-line semicolon/space geometry and counter identity
            // exclude unrelated scalar expressions from this bounded proof.
            typed_operator(guard, "lvalue-to-rvalue")
                && assigned_local_reference(read, symbol)
                && source_name_span(read, counter_name)
                && guard.span == read.span
                && declaration_end.checked_add(1) == Some(guard.span.begin.byte)
                && guard.span.begin.line == guard.span.end.line
                && guard.span.begin.column
                    == statement.span.begin.column.checked_add(
                        guard
                            .span
                            .begin
                            .byte
                            .checked_sub(statement.span.begin.byte)?,
                    )?
        } else {
            typed_bounded_loop_comparison(
                comparison,
                if counter_first {
                    load
                } else {
                    bound_node
                },
                if counter_first {
                    bound_node
                } else {
                    load
                },
            )
        };
        if !guard_proved
            || (comparison.operation.as_deref() == Some("<")
                && counter_first
                && start > MAX_STATIC_LOOP_ITERATIONS)
            || !typed_operator(load, "lvalue-to-rvalue")
            || !assigned_local_reference(read, symbol)
            || !span_within(&statement.span, &comparison.span)
            || !span_within(&comparison.span, &load.span)
            || !span_within(&comparison.span, &bound_node.span)
            || load.span != read.span
            || (!scalar_guard
                && if counter_first {
                    comparison.span.begin.byte != load.span.begin.byte
                        || !strict_source_order(load, bound_node)
                        || comparison.span.end.byte != bound_node.span.end.byte
                } else {
                    comparison.span.begin != bound_node.span.begin
                        || !strict_source_order(bound_node, load)
                        || comparison.span.end != load.span.end
                })
            || declaration_end >= comparison.span.begin.byte
        {
            return None;
        }
        let not_equal =
            scalar_guard || comparison.operation.as_deref() == Some("!=");
        let inclusive =
            matches!(comparison.operation.as_deref(), Some("<=" | ">="));
        let separated = guard.span.end.byte < self.peek()?.span.begin.byte;
        let increment_kind = self.peek()?.kind.as_str();
        if !matches!(
            increment_kind,
            "unary-expression"
                | "compound-assignment-expression"
                | "binary-expression"
        ) {
            return None;
        }
        let increment = self.take(statement.id, increment_kind)?;
        let operation = increment.operation.as_deref()?;
        let increment_read =
            self.take(increment.id, "declaration-reference-expression")?;
        // Preserve the exact source subtree for a non-unary increment.
        // The checked expression is pure, but its value may change in the
        // loop body. C evaluates the increment *after* each body execution.
        let (stride, step_descending, stride_proof) = match increment_kind {
            "unary-expression" => {
                // A discarded prefix/postfix increment or decrement has
                // no observable result beyond the proven counter update.
                let prefix = increment.span.end == increment_read.span.end
                    && increment.span.begin.byte
                        < increment_read.span.begin.byte;
                let postfix = increment.span.begin == increment_read.span.begin
                    && increment.span.end.line == increment_read.span.end.line
                    && increment
                        .span
                        .end
                        .byte
                        .checked_sub(increment_read.span.end.byte)
                        == Some(2)
                    && increment
                        .span
                        .end
                        .column
                        .checked_sub(increment_read.span.end.column)
                        == Some(2);
                (typed_operator(increment, operation)
                    && matches!(operation, "++" | "--")
                    && (prefix || postfix))
                    .then_some((1, operation == "--", None))?
            },
            "compound-assignment-expression" => {
                let step_start = self.position;
                let (value, step) = self.expression(increment.id, 0)?;
                let step_end = self.position;
                let stride = u8::try_from(value).ok()?;
                (typed_operator(increment, increment.operation.as_deref()?)
                    && matches!(
                        increment.operation.as_deref(),
                        Some("+=" | "-=")
                    )
                    && (1..=MAX_STATIC_LOOP_ITERATIONS).contains(&stride)
                    && increment.span.begin.byte
                        == increment_read.span.begin.byte
                    && increment.span.end == step.span.end
                    && increment_read.span.end.line == step.span.end.line
                    && step.span.begin.line == step.span.end.line
                    && increment_read
                        .span
                        .end
                        .byte
                        .checked_add(2)
                        .is_some_and(|minimum| minimum <= step.span.begin.byte)
                    && step
                        .span
                        .begin
                        .byte
                        .checked_sub(increment_read.span.end.byte)
                        .is_some_and(|gap| gap <= 16)
                    && span_within(&increment.span, &step.span))
                .then_some((
                    stride,
                    increment.operation.as_deref() == Some("-="),
                    Some((step_start, step_end, increment.id, step)),
                ))?
            },
            "binary-expression" => {
                // A conventional `i = i + 1U` or `i = i - 2U` step
                // reads the same induction variable exactly once. The
                // two source operators each have one adjacent space;
                // neither reassignment from another local nor a nested
                // effect can masquerade as an induction update.
                let rhs = self.take(increment.id, "binary-expression")?;
                let step_operator = rhs.operation.as_deref()?;
                let step_load = self.take(rhs.id, "cast-expression")?;
                let rhs_read = self
                    .take(step_load.id, "declaration-reference-expression")?;
                let step_start = self.position;
                let (value, step) = self.expression(rhs.id, 0)?;
                let step_end = self.position;
                let stride = u8::try_from(value).ok()?;
                let step_line = rhs.span.begin.line;
                (typed_operator(increment, "=")
                    && matches!(step_operator, "+" | "-")
                    && typed_operator(rhs, step_operator)
                    && typed_operator(step_load, "lvalue-to-rvalue")
                    && assigned_local_reference(rhs_read, symbol)
                    && source_name_span(rhs_read, counter_name)
                    && (1..=MAX_STATIC_LOOP_ITERATIONS).contains(&stride)
                    && increment.span.begin == increment_read.span.begin
                    && increment.span.end == rhs.span.end
                    && step_load.span == rhs_read.span
                    && rhs.span.begin == step_load.span.begin
                    && rhs.span.end == step.span.end
                    && span_within(&increment.span, &rhs.span)
                    && span_within(&rhs.span, &step.span)
                    && increment_read.span.end.line == step_line
                    && rhs.span.end.line == step_line
                    && step.span.begin.line == step_line
                    && step.span.end.line == step_line
                    && rhs
                        .span
                        .begin
                        .byte
                        .checked_sub(increment_read.span.end.byte)
                        == Some(3)
                    && rhs
                        .span
                        .begin
                        .column
                        .checked_sub(increment_read.span.end.column)
                        == Some(3)
                    && step
                        .span
                        .begin
                        .byte
                        .checked_sub(step_load.span.end.byte)
                        == Some(3)
                    && step
                        .span
                        .begin
                        .column
                        .checked_sub(step_load.span.end.column)
                        == Some(3))
                .then_some((
                    stride,
                    step_operator == "-",
                    Some((step_start, step_end, rhs.id, step)),
                ))?
            },
            _ => return None,
        };
        // `!=` determines direction from its proven step. For ordered
        // comparisons the step must agree with the guard's direction.
        let descending = if scalar_guard {
            true
        } else if not_equal {
            step_descending
        } else if counter_first {
            matches!(comparison.operation.as_deref(), Some(">" | ">="))
        } else {
            matches!(comparison.operation.as_deref(), Some("<" | "<="))
        };
        if step_descending != descending {
            return None;
        }
        if !assigned_local_reference(increment_read, symbol)
            || !span_within(&statement.span, &increment.span)
            || !span_within(&increment.span, &increment_read.span)
            || !separated
            || (scalar_guard
                && (increment.span.begin.line != guard.span.end.line
                    || increment.span.begin.byte
                        != guard.span.end.byte.checked_add(2)?
                    || increment.span.begin.column
                        != guard.span.end.column.checked_add(2)?))
        {
            return None;
        }
        // Clang directly parents an unbraced nested control or switch
        // statement to its outer `for`, without inventing a scope. The
        // child must fill the entire remainder of the outer statement.
        let unbraced_control = matches!(
            self.peek()?.kind.as_str(),
            "for-statement"
                | "while-statement"
                | "do-statement"
                | "if-statement"
                | "switch-statement"
        );
        let loop_body = if unbraced_control {
            statement
        } else {
            self.take(statement.id, "compound-statement")?
        };
        if (!unbraced_control && !clean(loop_body))
            || !span_within(&statement.span, &loop_body.span)
            || increment.span.end.byte >= self.peek()?.span.begin.byte
            || (!unbraced_control
                && loop_body.span.end.byte != statement.span.end.byte)
            || (unbraced_control
                && (self.peek()?.parent != statement.id
                    || self.peek()?.span.end != statement.span.end))
        {
            return None;
        }
        let body_start = self.position;
        self.loop_counters.push(symbol);
        let mut body_end = None;
        let continues =
            |value: u8, limit: u8, guards: &[AdditionalGuard<'_>]| {
                let induction = if not_equal {
                    value != limit
                } else if descending {
                    value > limit || (inclusive && value == limit)
                } else {
                    value < limit || (inclusive && value == limit)
                };
                // Preserve C's left-associative Boolean semantics. All
                // admitted right operands are pure and defined, so their
                // independent proof is safe even on a short-circuit path.
                guards.iter().fold(
                    induction,
                    |previous, (_, _, operator, _, selected)| match operator
                        .operation
                        .as_deref()
                    {
                        Some("||") => previous || *selected,
                        _ => previous && *selected,
                    },
                )
            };
        if !continues(start, bound, &additional_guards) {
            // Even a nonexecuted for body must be a complete, admissible
            // source subtree. No speculative state or output may escape.
            self.skip_loop_body(loop_body)?;
            body_end = Some(self.position);
        }
        let mut counter_value = start;
        let mut trips = 0;
        while continues(counter_value, bound, &additional_guards) {
            if trips >= MAX_STATIC_LOOP_ITERATIONS
                || (not_equal
                    && ((descending && counter_value < bound)
                        || (!descending && counter_value > bound)))
            {
                // `!=` must reach the bound without crossing it; a
                // would-be unsigned wrap or nondivisible stride refuses.
                return None;
            }
            self.position = body_start;
            self.loop_body(loop_body)?;
            if body_end
                .is_some_and(|expected_end| self.position != expected_end)
            {
                return None;
            }
            body_end = Some(self.position);
            // Inner automatic locals must not remain visible after the brace.
            self.locals.truncate(outer_len.checked_add(1)?);
            if self.locals.get(outer_len)?.value
                != Some(u32::from(counter_value))
            {
                return None;
            }
            match self.loop_exit {
                Some(LoopExit::Break) => {
                    self.loop_exit = None;
                    break;
                },
                Some(LoopExit::Return) => break,
                _ => self.loop_exit = None,
            }
            let current_stride =
                if let Some((stride_start, end, parent, source)) = stride_proof
                {
                    self.position = stride_start;
                    let (value, replayed) = self.expression(parent, 0)?;
                    (self.position == end && replayed.span == source.span)
                        .then_some(u8::try_from(value).ok()?)?
                } else {
                    stride
                };
            if !(1..=MAX_STATIC_LOOP_ITERATIONS).contains(&current_stride) {
                return None;
            }
            counter_value = if descending {
                counter_value.checked_sub(current_stride)?
            } else {
                counter_value.checked_add(current_stride)?
            };
            let current_counter = self.locals.get_mut(outer_len)?;
            current_counter.value = Some(u32::from(counter_value));
            current_counter.source = increment;
            trips = trips.checked_add(1)?;
            // Recheck the *same* complete Clang bound subtree with the
            // updated local environment, refusing changed ancestry or an
            // unrepresentable bound before the next comparison.
            if !scalar_guard {
                bound = self.replay_for_bound(
                    comparison,
                    bound_node,
                    (bound_start, bound_end),
                )?;
            }
            self.replay_additional_guards(&mut additional_guards)?;
        }
        self.position = body_end?;
        self.locals.truncate(outer_len);
        (self.loop_counters.pop()? == symbol).then_some(statement.span.end.byte)
    }

    /// Admit up to eight distinct source-ordered case labels, including
    /// nested empty-label groups and an optional final default. Each arm must
    /// prove one to four ordered effects and its own switch-local break;
    /// only the selected arm's state and output escape into the enclosing loop.
    #[expect(
        clippy::cognitive_complexity,
        reason = "closed Clang ancestry and source-ordered switch outputs"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "closed source-ordered grouped switch proof"
    )]
    fn static_switch(&mut self, body: &Node, previous_end: u32) -> Option<u32> {
        if self.switch_depth >= MAX_STATIC_SWITCH_DEPTH {
            return None;
        }
        self.switch_depth = self.switch_depth.checked_add(1)?;
        let statement = self.take(body.id, "switch-statement")?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
            || self.loop_exit.is_some()
        {
            return None;
        }
        let (selected, condition) = self.expression(statement.id, 0)?;
        // Require ordinary `switch (` punctuation. A Clang AST supplied
        // without source text cannot silently invent a different construct.
        if condition.span.begin.line != statement.span.begin.line
            || condition
                .span
                .begin
                .byte
                .checked_sub(statement.span.begin.byte)
                != Some(8)
            || condition
                .span
                .begin
                .column
                .checked_sub(statement.span.begin.column)
                != Some(8)
        {
            return None;
        }
        let scope = self.take(statement.id, "compound-statement")?;
        if !clean(scope)
            || !span_within(&statement.span, &scope.span)
            || scope.span.end != statement.span.end
            || condition.span.end.byte >= scope.span.begin.byte
        {
            return None;
        }
        let mut replay =
            SwitchReplay::new(selected, scope, self.locals.clone());
        loop {
            if self.switch_middle_default(scope, &mut replay)? {
                continue;
            }
            if self.peek()?.kind != "case-statement" {
                break;
            }
            self.switch_case_group(scope, &mut replay)?;
        }
        if replay.case_values.is_empty() {
            return None;
        }
        let (default_effect, last_break) =
            self.switch_resolve_default(scope, statement, &mut replay)?;
        if last_break >= scope.span.end.byte
            || self
                .peek()
                .is_some_and(|node| node.span.begin.byte < scope.span.end.byte)
        {
            return None;
        }
        if let Some(chosen) = replay.selected_effect.or(default_effect) {
            self.locals = chosen.locals;
            self.outputs.extend(chosen.outputs);
            self.loop_exit = chosen.loop_exit;
        } else {
            self.locals = replay.starting_locals;
        }
        self.switch_depth = self.switch_depth.checked_sub(1)?;
        Some(statement.span.end.byte)
    }

    /// Replay a source-proven `while (predicate) { ... }` over known locals.
    /// Admit at most three nested while/do bodies (including within a for);
    /// an inner break ends the nearest active loop.
    /// Recheck each condition after a body execution, or validate a skipped
    /// body on shadow state without publishing its writes or output effects.
    /// Unsupported bodies and unbounded loops refuse.
    fn static_while(&mut self, body: &Node, previous_end: u32) -> Option<u32> {
        let statement = self.take(body.id, "while-statement")?;
        if !clean(statement)
            || !span_within(&body.span, &statement.span)
            || previous_end > statement.span.begin.byte
            || self.while_depth.checked_add(self.do_depth)?
                >= MAX_STATIC_WHILE_DO_DEPTH
        {
            return None;
        }
        let condition_start = self.position;
        let outer_len = self.locals.len();
        let mut body_end = None;
        self.while_depth = self.while_depth.checked_add(1)?;
        for iteration in 0..=MAX_STATIC_LOOP_ITERATIONS {
            self.position = condition_start;
            let (continue_loop, condition) = self.condition(statement)?;
            let loop_body = self.while_body_node(statement, condition)?;
            if !continue_loop {
                self.skip_or_resume_body(loop_body, body_end)?;
                self.while_depth = self.while_depth.checked_sub(1)?;
                return Some(statement.span.end.byte);
            }
            if iteration == MAX_STATIC_LOOP_ITERATIONS {
                return None;
            }
            self.loop_body(loop_body)?;
            if body_end.is_some_and(|end| self.position != end) {
                return None;
            }
            body_end = Some(self.position);
            // Locals declared in the braces never escape an iteration.
            self.locals.truncate(outer_len);
            if matches!(
                self.loop_exit,
                Some(LoopExit::Break | LoopExit::Return)
            ) {
                self.loop_exit =
                    self.loop_exit.filter(|exit| *exit == LoopExit::Return);
                self.while_depth = self.while_depth.checked_sub(1)?;
                return Some(statement.span.end.byte);
            }
            self.loop_exit = None;
            // A source-proven `continue` goes to the next predicate check.
        }
        None
    }

    /// Capture one checked source effect before resetting for the next arm.
    /// Nested dispatch and conditionals may contain two ordered outputs.
    fn switch_arm_effect(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<SwitchArmEffect<'node>> {
        let begin_line = self.peek()?.span.begin.line;
        let (end, outputs) = match self.peek()?.kind.as_str() {
            "call-expression"
                if self.switch_depth <= MAX_STATIC_SWITCH_DEPTH =>
            {
                let output = checked_call(self, body, previous_end)?;
                (output.call.span.end.byte, vec![output])
            },
            "binary-expression" | "compound-assignment-expression" => {
                (self.assignment(body, previous_end)?.0, Vec::new())
            },
            "if-statement" => {
                self.switch_conditional_effect(body, previous_end)?
            },
            "switch-statement" => {
                // A nested dispatch may emit two source-checked bytes.
                // Capture rather than publishing that effect: the enclosing
                // switch replays selected and unselected arms independently,
                // and only its final selected path may publish guest I/O.
                let output_count = self.outputs.len();
                let end = self.static_switch(body, previous_end)?;
                (end, self.bounded_arm_outputs(output_count)?)
            },
            _ => return None,
        };
        // A selected inner switch can continue the surrounding C loop.
        // Capture that exit in the arm rather than exposing it while the
        // outer switch proves its other, unselected dispatch paths.
        let loop_exit = self.loop_exit.take();
        if loop_exit.is_some()
            && (self.switch_depth != 1 || loop_exit != Some(LoopExit::Continue))
        {
            return None;
        }
        Some(SwitchArmEffect {
            begin_line,
            end,
            locals: self.locals.clone(),
            loop_exit,
            outputs,
        })
    }

    /// Clang parents only the first statement below a case/default label;
    /// subsequent statements are direct children of the switch compound.
    /// Admit at most three additional effects, with at most two outputs.
    /// After an output, allow a checked unsigned assignment before the
    /// next output without discarding either effect or its source order.
    fn switch_arm_tail(
        &mut self,
        scope: &Node,
        effect: SwitchArmEffect<'node>,
    ) -> Option<(SwitchArmEffect<'node>, u32)> {
        let (finished, end) =
            self.switch_arm_tail_or_fallthrough(scope, effect)?;
        Some((finished, end?))
    }

    /// A nonempty case may fall into the next case or final default label.
    /// Keep its real state: both direct and carried entries must be replayed.
    /// An output followed by another case is not admitted by this grammar.
    fn switch_arm_tail_or_fallthrough(
        &mut self,
        scope: &Node,
        mut effect: SwitchArmEffect<'node>,
    ) -> Option<SwitchTail<'node>> {
        for _ in 0u8..=3 {
            let next = self.peek()?;
            if next.kind == "break-statement" {
                let end = self.switch_break(scope, effect.end)?;
                return Some((effect, Some(end)));
            }
            // A nested continue skips the remainder of the enclosing switch
            // arm. Permit only its checked, source-ordered terminal break;
            // arbitrary dead writes or output cannot be silently discarded.
            if effect.loop_exit.is_some() && next.kind != "break-statement" {
                return None;
            }
            if next.kind == "continue-statement" {
                // Continue targets the nearest enclosing loop regardless of
                // the number of nested switch statements.
                return self.switch_continue_tail(scope, effect);
            }
            if matches!(
                next.kind.as_str(),
                "case-statement" | "default-statement"
            ) {
                return (next.parent == scope.id
                    && next.span.begin.byte > effect.end
                    && effect.outputs.is_empty())
                .then_some((effect, None));
            }
            if next.parent != scope.id
                || next.span.begin.byte <= effect.end
                || (!effect.outputs.is_empty()
                    && !matches!(
                        next.kind.as_str(),
                        "call-expression"
                            | "binary-expression"
                            | "compound-assignment-expression"
                    ))
                || (effect.outputs.len() >= MAX_SWITCH_ARM_OUTPUTS
                    && next.kind == "call-expression")
            {
                return None;
            }
            let additional = self.switch_arm_effect(scope, effect.end)?;
            effect.end = additional.end;
            if effect.outputs.len().checked_add(additional.outputs.len())?
                > MAX_SWITCH_ARM_OUTPUTS
            {
                return None;
            }
            effect.outputs.extend(additional.outputs);
            effect.locals = additional.locals;
        }
        None
    }

    /// Clang parents switch-local break statements to the switch's braces;
    /// unlike a loop break, they must not alter the enclosing loop state.
    fn switch_break(&mut self, scope: &Node, previous_end: u32) -> Option<u32> {
        let statement = self.take(scope.id, "break-statement")?;
        if !clean(statement)
            || !span_within(&scope.span, &statement.span)
            || previous_end >= statement.span.begin.byte
            || statement.span.begin.line != statement.span.end.line
            || statement
                .span
                .end
                .byte
                .checked_sub(statement.span.begin.byte)
                != Some(5)
            || statement
                .span
                .end
                .column
                .checked_sub(statement.span.begin.column)
                != Some(5)
        {
            return None;
        }
        Some(statement.span.end.byte)
    }

    fn switch_case_group(
        &mut self,
        scope: &Node,
        replay: &mut SwitchReplay<'node>,
    ) -> Option<()> {
        // A default nested below a case is the final switch label.
        if replay.grouped_default_effect.is_some() {
            return None;
        }
        let (case, previous_label_end, group_selected) =
            self.switch_case_labels(scope, replay)?;
        let outer_case_end = &case.span.end;
        // Clang also nests a final `default` below a preceding empty
        // case label. Both dispatch destinations share the same effect.
        // Every arm observes exactly the state before switch dispatch.
        self.locals.clone_from(&replay.starting_locals);
        let has_grouped_default = self.peek().is_some_and(|node| {
            node.kind == "default-statement" && node.parent == case.id
        });
        if has_grouped_default
            && (replay.middle_default_effect.is_some()
                || !replay.pending_fallthrough.is_empty())
        {
            return None;
        }
        let arm_body_position = self.position;
        let effect = if has_grouped_default {
            self.switch_grouped_default(case, previous_label_end)?
        } else {
            self.switch_arm_effect(case, previous_label_end)?
        };
        if effect.end != outer_case_end.byte {
            return None;
        }
        let (finished, break_end) =
            self.switch_arm_tail_or_fallthrough(scope, effect)?;
        let end_position = self.position;
        let mut next_fallthrough = self.switch_replay_cases(
            scope,
            (
                case,
                previous_label_end,
                arm_body_position,
                end_position,
                break_end,
            ),
            replay,
        )?;
        replay.previous_arm_end = break_end.unwrap_or(finished.end);
        if group_selected {
            replay.selected_effect = Some(finished.clone());
        }
        if break_end.is_none() {
            if next_fallthrough.len() >= MAX_STATIC_SWITCH_CASES {
                return None;
            }
            next_fallthrough.push((finished.clone(), group_selected));
        }
        replay.pending_fallthrough = next_fallthrough;
        if has_grouped_default {
            replay.grouped_default_effect = Some(finished);
        }
        Some(())
    }

    fn switch_case_labels(
        &mut self,
        scope: &Node,
        replay: &mut SwitchReplay<'node>,
    ) -> Option<CaseGroup<'node>> {
        let mut case = self.take(scope.id, "case-statement")?;
        let outer_case_end = &case.span.end;
        let mut previous_label_end = replay.previous_arm_end;
        let mut group_selected = false;
        loop {
            if replay.case_values.len() >= MAX_STATIC_SWITCH_CASES
                || !clean(case)
                || !span_within(&scope.span, &case.span)
                || previous_label_end >= case.span.begin.byte
                || case.span.end != *outer_case_end
            {
                return None;
            }
            let constant = self.take(case.id, "constant-expression")?;
            let label = self.take(constant.id, "integer-literal")?;
            let case_value = literal_u32(label)?;
            if constant.type_name.as_deref() != Some("u32")
                || !bare_cast_metadata(constant)
                || constant.operation.is_some()
                || constant.constant_integer.as_deref()
                    != Some(case_value.to_string().as_str())
                || !span_within(&case.span, &constant.span)
                || constant.span != label.span
                || constant.span.begin.byte.checked_sub(case.span.begin.byte)
                    != Some(5)
                || constant
                    .span
                    .begin
                    .column
                    .checked_sub(case.span.begin.column)
                    != Some(5)
                || constant.span.begin.line != case.span.begin.line
                || replay.case_values.contains(&case_value)
            {
                return None;
            }
            replay.case_values.push(case_value);
            group_selected |= replay.selected == case_value;
            previous_label_end = constant.span.end.byte;
            // Clang nests adjacent labels with no intervening statement:
            // `case 0U: case 2U: putchar(...);` is a single C arm.
            // A case with any preceding effect is *not* a label group.
            if !self.peek().is_some_and(|node| {
                node.kind == "case-statement" && node.parent == case.id
            }) {
                break;
            }
            let nested = self.take(case.id, "case-statement")?;
            if !span_within(&case.span, &nested.span)
                || nested.span.end != case.span.end
                || nested.span.begin.byte <= previous_label_end
            {
                return None;
            }
            case = nested;
        }
        Some((case, previous_label_end, group_selected))
    }

    fn switch_conditional_effect(
        &mut self,
        body: &Node,
        previous_end: u32,
    ) -> Option<OutputEffects<'node>> {
        // Both sides of an inner conditional receive source-checked
        // replay, but only the selected path may affect the enclosing
        // switch arm. Capture its bounded outputs until outer
        // dispatch has finished proving every unselected case.
        let first = self.position;
        let statement = self.peek()?;
        let predicate = self.nodes.get(first.checked_add(1)?)?;
        let statement_id = statement.id;
        if predicate.parent != statement_id
            || predicate.span.begin.line != statement.span.begin.line
            || predicate
                .span
                .begin
                .byte
                .checked_sub(statement.span.begin.byte)
                != Some(4)
            || predicate
                .span
                .begin
                .column
                .checked_sub(statement.span.begin.column)
                != Some(4)
        {
            return None;
        }
        let output_count = self.outputs.len();
        let end = self.conditional(body, previous_end, 0)?;
        // This switch-local grammar requires complete braced arms.
        // The final direct arm must also agree on Clang's closing
        // column, not just the end byte of the whole if statement.
        let last_arm =
            self.nodes.get(first..self.position)?.iter().rev().find(
                |node| {
                    node.parent == statement.id
                        && node.kind == "compound-statement"
                },
            )?;
        if last_arm.span.end != statement.span.end
            || self.loop_exit.is_some()
            || self.return_node.is_some()
        {
            return None;
        }
        Some((end, self.bounded_arm_outputs(output_count)?))
    }

    fn switch_continue_tail(
        &mut self,
        scope: &Node,
        mut effect: SwitchArmEffect<'node>,
    ) -> Option<SwitchTail<'node>> {
        let end = self.loop_exit_statement(scope, effect.end)?;
        if self.loop_exit.take() != Some(LoopExit::Continue) {
            return None;
        }
        effect.loop_exit = Some(LoopExit::Continue);
        Some((effect, Some(end)))
    }

    fn switch_default_effect(
        &mut self,
        default: &Node,
    ) -> Option<SwitchArmEffect<'node>> {
        let effect =
            self.switch_arm_effect(default, default.span.begin.byte)?;
        (effect.end == default.span.end.byte
            && effect.begin_line > default.span.begin.line)
            .then_some(effect)
    }

    fn switch_default_label(
        &mut self,
        parent: &Node,
        previous_end: u32,
    ) -> Option<&'node Node> {
        let default = self.take(parent.id, "default-statement")?;
        (clean(default)
            && span_within(&parent.span, &default.span)
            && previous_end < default.span.begin.byte)
            .then_some(default)
    }

    fn switch_direct_default(
        &mut self,
        scope: &Node,
        replay: &mut SwitchReplay<'node>,
    ) -> Option<ResolvedDefault<'node>> {
        let default =
            self.switch_default_label(scope, replay.previous_arm_end)?;
        self.locals.clone_from(&replay.starting_locals);
        let body_position = self.position;
        let initial = self.switch_default_effect(default)?;
        let (effect, end) = self.switch_arm_tail(scope, initial)?;
        let end_position = self.position;
        // Reconsume the complete default subtree for every carried entry,
        // with the same source-node boundary and terminal break.
        for (previous, selected_previous) in
            take(&mut replay.pending_fallthrough)
        {
            self.locals = previous.locals;
            self.position = body_position;
            let carried_initial = self.switch_default_effect(default)?;
            let (carried, replay_end) =
                self.switch_arm_tail(scope, carried_initial)?;
            if replay_end != end || self.position != end_position {
                return None;
            }
            if selected_previous {
                replay.selected_effect = Some(carried);
            }
        }
        Some((Some(effect), end))
    }

    /// Require the final switch-local break exactly before the closing brace.
    /// A non-final default does not weaken this case/no-default closure.
    fn switch_final_break(
        &self,
        scope: &Node,
        statement: &Node,
        previous_arm_end: u32,
    ) -> Option<()> {
        let final_break = self.nodes.get(self.position.checked_sub(1)?)?;
        (matches!(
            final_break.kind.as_str(),
            "break-statement" | "continue-statement"
        ) && final_break.parent == scope.id
            && final_break.span.end.byte == previous_arm_end
            && final_break.span.end.line.checked_add(1)? == scope.span.end.line
            && scope.span.end.byte.checked_sub(previous_arm_end)?
                == statement.span.begin.column.checked_add(2)?
            && scope.span.end.column
                == statement.span.begin.column.checked_add(1)?)
        .then_some(())
    }

    fn switch_grouped_default(
        &mut self,
        case: &Node,
        previous_label_end: u32,
    ) -> Option<SwitchArmEffect<'node>> {
        let default = self.switch_default_label(case, previous_label_end)?;
        if default.span.end != case.span.end {
            return None;
        }
        self.switch_default_effect(default)
    }

    fn switch_middle_default(
        &mut self,
        scope: &Node,
        replay: &mut SwitchReplay<'node>,
    ) -> Option<bool> {
        // A source-ordered `default` may precede later ordinary cases.
        // Admit it only with its own break: no implicit edge into or
        // out of this label is claimed by the bounded proof.
        let has_later_case = self.peek().is_some_and(|next| {
            next.kind == "default-statement"
                && self.nodes.iter().any(|later| {
                    later.kind == "case-statement"
                        && later.parent == scope.id
                        && later.span.begin.byte > next.span.begin.byte
                        && later.span.begin.byte < scope.span.end.byte
                })
        });
        if !has_later_case
            || replay.middle_default_effect.is_some()
            || replay.case_values.is_empty()
        {
            return Some(false);
        }
        if replay.grouped_default_effect.is_some()
            || !replay.pending_fallthrough.is_empty()
        {
            return None;
        }
        let default =
            self.switch_default_label(scope, replay.previous_arm_end)?;
        self.locals.clone_from(&replay.starting_locals);
        let initial = self.switch_default_effect(default)?;
        let (effect, end) = self.switch_arm_tail(scope, initial)?;
        if self.peek()?.kind != "case-statement" {
            return None;
        }
        replay.middle_default_effect = Some(effect);
        replay.previous_arm_end = end;
        Some(true)
    }

    fn switch_replay_cases(
        &mut self,
        scope: &Node,
        case_replay: CaseReplay<'_>,
        replay: &mut SwitchReplay<'node>,
    ) -> Option<CarriedEffects<'node>> {
        let (
            case,
            previous_label_end,
            arm_body_position,
            end_position,
            break_end,
        ) = case_replay;
        let mut next_fallthrough = Vec::new();
        for (previous, selected_previous) in
            take(&mut replay.pending_fallthrough)
        {
            // Reconsume the complete Clang subtree with the previous
            // case's real state, checking the same source-node boundary.
            self.locals = previous.locals;
            self.position = arm_body_position;
            let initial = self.switch_arm_effect(case, previous_label_end)?;
            let (carried, replay_end) =
                self.switch_arm_tail_or_fallthrough(scope, initial)?;
            if replay_end != break_end || self.position != end_position {
                return None;
            }
            if selected_previous {
                replay.selected_effect = Some(carried.clone());
            }
            if break_end.is_none() {
                next_fallthrough.push((carried, selected_previous));
            }
        }
        Some(next_fallthrough)
    }

    fn switch_resolve_default(
        &mut self,
        scope: &Node,
        statement: &Node,
        replay: &mut SwitchReplay<'node>,
    ) -> Option<ResolvedDefault<'node>> {
        if let Some(effect) = replay.grouped_default_effect.take() {
            return Some((Some(effect), replay.previous_arm_end));
        }
        if let Some(effect) = replay.middle_default_effect.take() {
            if !replay.pending_fallthrough.is_empty() {
                return None;
            }
            self.switch_final_break(scope, statement, replay.previous_arm_end)?;
            return Some((Some(effect), replay.previous_arm_end));
        }
        if self
            .peek()
            .is_some_and(|node| node.kind == "default-statement")
        {
            return self.switch_direct_default(scope, replay);
        }
        if !replay.pending_fallthrough.is_empty() {
            return None;
        }
        // With no matching case or default, the switch performs no effect.
        self.switch_final_break(scope, statement, replay.previous_arm_end)?;
        Some((None, replay.previous_arm_end))
    }

    fn take(&mut self, parent: u32, kind: &str) -> Option<&'node Node> {
        let node = self.peek()?;
        let id = u32::try_from(self.position).ok()?.checked_add(1)?;
        if !correct_node(node, id, parent, kind) {
            return None;
        }
        self.position = self.position.checked_add(1)?;
        Some(node)
    }

    /// Authenticate a skipped Boolean subtree without evaluating it.
    /// Undefined division may occur only in a pure, source-proven operand;
    /// the selected operand always follows strict C evaluation.
    fn unselected_condition_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        let start = self.position;
        if let Some((_, expression)) = self.condition_expression(parent, depth)
        {
            return Some(expression);
        }
        self.position = start;
        if depth > MAX_EXPRESSION_DEPTH {
            return None;
        }
        let next = self.peek()?;
        if next.type_name.as_deref() == Some("u32") {
            return self.unselected_expression(parent, depth);
        }
        match next.kind.as_str() {
            "parenthesized-expression" => {
                self.unselected_grouped_condition(parent, depth)
            },
            "unary-expression" => {
                self.unselected_negated_condition(parent, depth)
            },
            "cast-expression" => {
                self.unselected_signed_boolean_cast(parent, depth)
            },
            "binary-expression" => {
                let comparison = self.take(parent, "binary-expression")?;
                let operation = comparison.operation.as_deref()?;
                if !clean_i32_operator(comparison) {
                    return None;
                }
                let child_depth = depth.checked_add(1)?;
                if matches!(operation, "&&" | "||") {
                    return self
                        .unselected_logical_condition(comparison, child_depth);
                }
                if !matches!(operation, "==" | "!=" | "<" | "<=" | ">" | ">=") {
                    return None;
                }
                let left =
                    self.unselected_expression(comparison.id, child_depth)?;
                let right =
                    self.unselected_expression(comparison.id, child_depth)?;
                ordered_binary_spans(comparison, left, right)
                    .then_some(comparison)
            },
            _ => None,
        }
    }

    fn unselected_conditional(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        // C skips the entire conditional when its parent short-circuits.
        // Authenticate both arms and its predicate without executing
        // either arm, even when each contains undefined division.
        let conditional = self.take(parent, "conditional-expression")?;
        if !bare_typed_node(conditional)
            || conditional.type_name.as_deref() != Some("u32")
        {
            return None;
        }
        let child_depth = depth.checked_add(1)?;
        let condition =
            self.unselected_condition_expression(conditional.id, child_depth)?;
        let then_expression =
            self.unselected_expression(conditional.id, child_depth)?;
        let else_expression =
            self.unselected_expression(conditional.id, child_depth)?;
        ordered_ternary_spans(
            conditional,
            condition,
            then_expression,
            else_expression,
        )
        .then_some(conditional)
    }

    /// Check an unexecuted C ternary operand without requiring its division
    /// to be defined. The selected arm still uses the ordinary evaluator.
    /// A zero divisor is tolerated only for this source-proven pure subtree:
    /// neither an unsupported expression nor a side effect can be skipped.
    fn unselected_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        let start = self.position;
        if let Some((_, expression)) = self.expression(parent, depth) {
            return Some(expression);
        }
        // The speculative strict evaluation has no observable effects.
        // Restore the exact preorder cursor before validating the skipped
        // division's source shape (which cannot be evaluated in C).
        self.position = start;
        if depth >= MAX_EXPRESSION_DEPTH {
            return None;
        }
        match self.peek()?.kind.as_str() {
            "parenthesized-expression" => {
                return self.unselected_grouped_expression(parent, depth);
            },
            "unary-expression" => {
                // Authenticate the shape without evaluating its operand.
                return self.unselected_unary_expression(parent, depth);
            },
            "conditional-expression" => {
                return self.unselected_conditional(parent, depth);
            },
            "cast-expression" => {
                return self.unselected_unsigned_cast(parent, depth);
            },
            _ => (),
        }
        let binary = self.take(parent, "binary-expression")?;
        let operator = binary.operation.as_deref()?;
        if !matches!(
            operator,
            "+" | "-" | "*" | "/" | "%" | "<<" | ">>" | "^" | "&" | "|"
        ) || !typed_operator(binary, operator)
        {
            return None;
        }
        // Every descendant must be a pure source-proven unsigned C
        // expression, but none may be evaluated: zero divisors and out-of-
        // range shifts are valid within an entirely skipped C operand.
        // Selected expressions still use the strict evaluator above.
        let left =
            self.unselected_expression(binary.id, depth.checked_add(1)?)?;
        let right =
            self.unselected_expression(binary.id, depth.checked_add(1)?)?;
        ordered_binary_spans(binary, left, right).then_some(binary)
    }

    fn unselected_grouped_condition(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        let grouped = self.take(parent, "parenthesized-expression")?;
        let expression = self.unselected_condition_expression(
            grouped.id,
            depth.checked_add(1)?,
        )?;
        (grouped.type_name.as_deref() == Some("i32")
            && grouped.type_name == expression.type_name
            && bare_typed_node(grouped)
            && span_within(&grouped.span, &expression.span)
            && grouped.span.begin.byte < expression.span.begin.byte
            && expression.span.end.byte < grouped.span.end.byte)
            .then_some(grouped)
    }

    fn unselected_grouped_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        let grouped = self.take(parent, "parenthesized-expression")?;
        let expression =
            self.unselected_expression(grouped.id, depth.checked_add(1)?)?;
        if !bare_typed_node(grouped)
            || grouped.type_name.as_deref() != Some("u32")
            || !span_within(&grouped.span, &expression.span)
            || grouped.span.begin.byte >= expression.span.begin.byte
            || expression.span.end.byte >= grouped.span.end.byte
        {
            return None;
        }
        Some(grouped)
    }

    fn unselected_logical_condition(
        &mut self,
        comparison: &'node Node,
        child_depth: usize,
    ) -> Option<&'node Node> {
        // When the enclosing guard has skipped this entire
        // logical tree, neither nested operand is evaluated.
        // Authenticate both pure operands independently without
        // speculatively executing a zero-dividing branch.
        let left_type = self.peek()?.type_name.as_deref()?;
        if !matches!(left_type, "u32" | "i32") {
            return None;
        }
        let left =
            self.unselected_condition_expression(comparison.id, child_depth)?;
        let right_type = self.peek()?.type_name.as_deref()?;
        logical_operand_types(left_type, right_type)?;
        let right =
            self.unselected_condition_expression(comparison.id, child_depth)?;
        ordered_binary_spans(comparison, left, right).then_some(comparison)
    }

    fn unselected_negated_condition(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        let negation = self.take(parent, "unary-expression")?;
        let operand = self.unselected_condition_expression(
            negation.id,
            depth.checked_add(1)?,
        )?;
        (negation.operation.as_deref() == Some("!")
            && clean_i32_operator(negation)
            && span_within(&negation.span, &operand.span)
            && negation.span.begin.byte < operand.span.begin.byte
            && negation.span.end.byte == operand.span.end.byte)
            .then_some(negation)
    }

    fn unselected_signed_boolean_cast(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        if !self.source_authenticated {
            return None;
        }
        let cast = self.take(parent, "cast-expression")?;
        let operand = self
            .unselected_condition_expression(cast.id, depth.checked_add(1)?)?;
        signed_boolean_cast_shape(cast, operand).then_some(cast)
    }

    fn unselected_unary_expression(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        let unary = self.take(parent, "unary-expression")?;
        let operand =
            self.unselected_expression(unary.id, depth.checked_add(1)?)?;
        checked_unsigned_unary_span(unary, operand).then_some(unary)
    }

    // A skipped unsigned conversion cannot evaluate its operand. Require
    // the same source-authenticated shapes as the selected path, but never
    // trust a claimed constant when strict evaluation has failed.
    fn unselected_unsigned_cast(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<&'node Node> {
        if !self.source_authenticated {
            return None;
        }
        let cast = self.take(parent, "cast-expression")?;
        if cast.constant_integer.is_some() {
            return None;
        }
        let child_depth = depth.checked_add(1)?;
        match self.peek()?.type_name.as_deref()? {
            "u32" => {
                let operand =
                    self.unselected_expression(cast.id, child_depth)?;
                unsigned_identity_cast_shape(cast, operand).then_some(cast)
            },
            "i32" => {
                let predicate =
                    self.unselected_condition_expression(cast.id, child_depth)?;
                unsigned_boolean_cast_shape(cast, predicate, true)
                    .then_some(cast)
            },
            _ => None,
        }
    }

    fn unsigned_cast(
        &mut self,
        parent: u32,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        let cast = self.take(parent, "cast-expression")?;
        // A source-authenticated conversion between unsigned C32 scalar
        // types preserves all bits, even when Clang inserts another cast
        // for an equal-width unsigned int/long rank conversion.
        if self.source_authenticated
            && self.peek()?.type_name.as_deref() == Some("u32")
            && matches!(
                cast.operation.as_deref(),
                Some("integral-cast" | "no-op")
            )
        {
            return self.unsigned_identity_cast(cast, depth);
        }
        if cast.operation.as_deref() == Some("integral-cast") {
            // Pinned Clang attaches the evaluated unsigned value to
            // a cast from a nonnegative int literal. Prove the i32
            // leaf, the exact value, and either its shared source span
            // or a source-authenticated explicit unsigned type prefix.
            // This does not admit general signed arithmetic.
            if self.peek()?.kind == "integer-literal" {
                return self.unsigned_literal_cast(cast);
            }
            // A conversion of a proven C Boolean expression stores exactly
            // 0U or 1U. Authenticate an explicit type prefix through source
            // preflight; unrelated signed expressions are not Booleans.
            if !typed_operator(cast, "integral-cast")
                || self.peek()?.type_name.as_deref() != Some("i32")
            {
                return None;
            }
            let (selected, predicate) =
                self.condition_expression(cast.id, depth.checked_add(1)?)?;
            return unsigned_boolean_cast_shape(
                cast,
                predicate,
                self.source_authenticated,
            )
            .then_some((u32::from(selected), cast));
        }
        if !typed_operator(cast, "lvalue-to-rvalue") {
            return None;
        }
        let read = self.take(cast.id, "declaration-reference-expression")?;
        if !span_within(&cast.span, &read.span) || cast.span != read.span {
            return None;
        }
        Some((self.referenced(read)?.0, cast))
    }

    /// Prove both C unsigned comparison operands as complete pure expressions.
    /// Their source order, checked arithmetic, and exact Clang types are
    /// required even when a branch is determined at compile time.
    fn unsigned_comparison(
        &mut self,
        comparison: &'node Node,
    ) -> Option<(bool, &'node Node)> {
        let (left_value, left) = self.expression(comparison.id, 0)?;
        let (right_value, right) = self.expression(comparison.id, 0)?;
        if !ordered_binary_spans(comparison, left, right) {
            return None;
        }
        // The normalized operator is not itself source text. Within a
        // source line, insist on exact adjacent or symmetrically spaced
        // token width; a forged same-line < / != substitution must not
        // change a bounded C loop decision before guest publication.
        if left.span.end.line == right.span.begin.line {
            let width =
                u32::try_from(comparison.operation.as_deref()?.len()).ok()?;
            let gap = right.span.begin.byte.checked_sub(left.span.end.byte)?;
            if right.span.begin.column.checked_sub(left.span.end.column)
                != Some(gap)
                || (gap != width && gap != width.checked_add(2)?)
            {
                return None;
            }
        }
        let selected =
            checked_condition_comparison(comparison, left_value, right_value)?;
        Some((selected, comparison))
    }

    fn unsigned_identity_cast(
        &mut self,
        cast: &'node Node,
        depth: usize,
    ) -> Option<(u32, &'node Node)> {
        let (value, operand) =
            self.expression(cast.id, depth.checked_add(1)?)?;
        if !unsigned_identity_cast_shape(cast, operand)
            || cast.constant_integer.as_deref().is_some_and(|constant| {
                constant.parse::<u32>().ok() != Some(value)
            })
        {
            return None;
        }
        Some((value, cast))
    }

    fn unsigned_literal_cast(
        &mut self,
        cast: &'node Node,
    ) -> Option<(u32, &'node Node)> {
        let leaf = self.take(cast.id, "integer-literal")?;
        let signed = leaf.constant_integer.as_deref()?.parse::<i32>().ok()?;
        let value = u32::try_from(signed).ok()?;
        if leaf.type_name.as_deref() != Some("i32")
            || leaf.literal.as_deref() != leaf.constant_integer.as_deref()
            || !bare_literal_metadata(leaf)
            || cast.type_name.as_deref() != Some("u32")
            || cast.constant_integer.as_deref()
                != leaf.constant_integer.as_deref()
            || !bare_cast_metadata(cast)
            || !span_within(&cast.span, &leaf.span)
            || cast.span.end != leaf.span.end
            || (!self.source_authenticated && cast.span != leaf.span)
        {
            return None;
        }
        Some((value, cast))
    }

    fn while_body_node(
        &mut self,
        statement: &'node Node,
        condition: &Node,
    ) -> Option<&'node Node> {
        // Clang parents an unbraced control arm, switch, nested loop
        // or unary step directly to while, without a synthetic scope.
        let unbraced_effect = matches!(
            self.peek()?.kind.as_str(),
            "if-statement"
                | "for-statement"
                | "while-statement"
                | "do-statement"
                | "switch-statement"
                | "unary-expression"
        );
        let direct = self.peek()?;
        let first_body_byte = direct.span.begin.byte;
        // A directly nested while is a real, source-spelled body: the
        // outer predicate closes on its own line, followed by one newline
        // and a four-space deeper while. Reject inconsistent Clang spans
        // rather than trusting parent IDs alone for a repeated body.
        if direct.kind == "while-statement"
            && (condition.span.begin.line != statement.span.begin.line
                || condition.span.begin.byte
                    != statement.span.begin.byte.checked_add(7)?
                || condition.span.begin.column
                    != statement.span.begin.column.checked_add(7)?
                || condition.span.end.line != statement.span.begin.line
                || direct.span.begin.line
                    != statement.span.begin.line.checked_add(1)?
                || direct.span.begin.column
                    != statement.span.begin.column.checked_add(4)?
                || direct.span.begin.byte.checked_sub(condition.span.end.byte)
                    != direct.span.begin.column.checked_add(1))
        {
            return None;
        }
        let loop_body = if unbraced_effect {
            statement
        } else {
            self.take(statement.id, "compound-statement")?
        };
        if (!unbraced_effect && !clean(loop_body))
            || !span_within(&statement.span, &loop_body.span)
            || condition.span.end.byte
                >= if unbraced_effect {
                    first_body_byte
                } else {
                    loop_body.span.begin.byte
                }
            || (!unbraced_effect && loop_body.span.end != statement.span.end)
            || (unbraced_effect
                && (self.peek()?.parent != statement.id
                    || self.peek()?.span.end != statement.span.end))
        {
            return None;
        }
        Some(loop_body)
    }
}

/// Match the comma and space between adjacent declarations.
fn previous_declarator_gap(
    previous: &Node,
    variable: &Node,
    statement: &Node,
    name_start: u32,
) -> Option<()> {
    let line = previous.span.end.line;
    let name_column = name_start
        .checked_sub(statement.span.begin.byte)?
        .checked_add(statement.span.begin.column)?;
    (line == variable.span.end.line
        && line == statement.span.begin.line
        && previous.span.end.byte.checked_add(2) == Some(name_start)
        && previous.span.end.column.checked_add(2) == Some(name_column))
    .then_some(())
}

const fn strict_source_order(left: &Node, right: &Node) -> bool {
    left.span.end.byte < right.span.begin.byte
}

fn conditional_loop_arm_gap(
    statement: &Node,
    arm: &Node,
    previous: &Node,
    opening_gap: u32,
) -> Option<()> {
    let previous_end = previous.span.end.byte;
    // A source-proven `if` may directly own a post-test or
    // pre-test loop. Preserve both arms of an `else` and require
    // exact indentation/keyword geometry, rather than trusting
    // Clang ancestry alone. A do-loop's final semicolon occupies
    // one additional source byte before the `else` keyword.
    let expected_gap = if opening_gap == 2 {
        statement.span.begin.column.checked_add(5)?
    } else if opening_gap == 6 {
        statement.span.begin.column.checked_mul(2)?.checked_add(
            if previous.kind == "do-statement" {
                9
            } else {
                8
            },
        )?
    } else {
        return None;
    };
    let expected_lines = if opening_gap == 2 {
        1
    } else {
        2
    };
    if (arm.span.end.byte == statement.span.end.byte
        && arm.span.end != statement.span.end)
        || arm.span.begin.line
            != previous.span.end.line.checked_add(expected_lines)?
        || arm.span.begin.column
            != statement.span.begin.column.checked_add(4)?
        || arm.span.begin.byte.checked_sub(previous_end) != Some(expected_gap)
        || (opening_gap == 6
            && previous.span.begin.column != arm.span.begin.column)
    {
        return None;
    }
    Some(())
}

// Map only the plain and checked compound assignments admitted by this proof.
fn assignment_operator<'operator>(
    kind: &str,
    operator: &'operator str,
) -> Option<AssignmentOperator<'operator>> {
    if kind == "binary-expression" {
        return (operator == "=").then_some(AssignmentOperator::Plain);
    }
    if kind != "compound-assignment-expression" {
        return None;
    }
    let arithmetic = operator.strip_suffix('=')?;
    matches!(
        arithmetic,
        "+" | "-" | "^" | "&" | "|" | "*" | "/" | "%" | "<<" | ">>"
    )
    .then_some(AssignmentOperator::Compound(arithmetic))
}

fn logical_operand_types(left: &str, right: &str) -> Option<()> {
    (matches!(right, "u32" | "i32") && (left != "u32" || right != "u32"))
        .then_some(())
}

// The authenticated source path already checked the exact operator token,
// longest punctuator, direct operand, and every physical coordinate. Retain
// the old contiguous two-byte proof for JSON-only callers.
fn standalone_step_span(
    step: &Node,
    read: &Node,
    source_authenticated: bool,
) -> bool {
    if !span_within(&step.span, &read.span)
        || read.span.begin.line != read.span.end.line
    {
        return false;
    }
    if source_authenticated {
        return (step.span.begin.byte < read.span.begin.byte
            && read.span.end == step.span.end)
            || (step.span.begin == read.span.begin
                && read.span.end.byte < step.span.end.byte);
    }
    if step.span.begin.line != step.span.end.line
        || step.span.begin.line != read.span.begin.line
    {
        return false;
    }
    let prefix = read.span.begin.byte.checked_sub(step.span.begin.byte)
        == Some(2)
        && read.span.begin.column.checked_sub(step.span.begin.column)
            == Some(2)
        && read.span.end == step.span.end;
    let postfix = step.span.begin == read.span.begin
        && step.span.end.byte.checked_sub(read.span.end.byte) == Some(2)
        && step.span.end.column.checked_sub(read.span.end.column) == Some(2);
    prefix || postfix
}

fn compound_assignment_gap(
    left: &Node,
    right: &Node,
    operator: &str,
) -> Option<()> {
    let gap = u32::try_from(operator.len()).ok()?.checked_add(2)?;
    (left.span.end.line == right.span.begin.line
        && right.span.begin.byte.checked_sub(left.span.end.byte) == Some(gap)
        && right.span.begin.column.checked_sub(left.span.end.column)
            == Some(gap))
    .then_some(())
}

/// Preserve the selected-evaluation grammar for skipped operands as well:
/// signs require one adjacent opening parenthesis, unlike bitwise NOT.
fn checked_unsigned_unary_span(unary: &Node, operand: &Node) -> bool {
    let Some(operation) = unary.operation.as_deref() else {
        return false;
    };
    matches!(operation, "~" | "+" | "-")
        && typed_operator(unary, operation)
        && span_within(&unary.span, &operand.span)
        && unary.span.begin.byte < operand.span.begin.byte
        && unary.span.end.byte == operand.span.end.byte
        && (operation == "~"
            || (operand.kind == "parenthesized-expression"
                && unary.span.begin.line == operand.span.begin.line
                && operand.span.begin.byte.checked_sub(unary.span.begin.byte)
                    == Some(1)
                && operand
                    .span
                    .begin
                    .column
                    .checked_sub(unary.span.begin.column)
                    == Some(1)))
}

/// Require a fully covered source-ordered binary expression, not a
/// detached operand or an unchecked trailing effect.
fn ordered_binary_spans(expression: &Node, left: &Node, right: &Node) -> bool {
    span_within(&expression.span, &left.span)
        && span_within(&expression.span, &right.span)
        && expression.span.begin == left.span.begin
        && left.span.end.byte < right.span.begin.byte
        && right.span.end == expression.span.end
        && (left.span.end.line != right.span.begin.line
            || right.span.begin.byte.checked_sub(left.span.end.byte)
                == right.span.begin.column.checked_sub(left.span.end.column))
}

/// Require all three operands of `condition ? then : else` in exact C
/// lexical order, including the complete selected and unselected subtrees.
const fn ordered_ternary_spans(
    expression: &Node,
    condition: &Node,
    then_expression: &Node,
    else_expression: &Node,
) -> bool {
    span_within(&expression.span, &condition.span)
        && span_within(&expression.span, &then_expression.span)
        && span_within(&expression.span, &else_expression.span)
        && expression.span.begin.byte == condition.span.begin.byte
        && expression.span.begin.line == condition.span.begin.line
        && expression.span.begin.column == condition.span.begin.column
        && condition.span.end.byte < then_expression.span.begin.byte
        && then_expression.span.end.byte < else_expression.span.begin.byte
        && else_expression.span.end.byte == expression.span.end.byte
        && else_expression.span.end.line == expression.span.end.line
        && else_expression.span.end.column == expression.span.end.column
}

/// Evaluate exact unsigned-C operators after both source operands are proven.
/// C `unsigned` arithmetic wraps modulo 2^32; narrowing happens at stores.
fn checked_u32_binary(operator: &str, left: u32, right: u32) -> Option<u32> {
    match operator {
        "+" => Some(left.wrapping_add(right)),
        "-" => Some(left.wrapping_sub(right)),
        "*" => Some(left.wrapping_mul(right)),
        "/" => left.checked_div(right),
        "%" => left.checked_rem(right),
        // C unsigned shifts discard high bits; counts must be below 32.
        "<<" => left.checked_shl(right),
        ">>" => left.checked_shr(right),
        "^" => Some(left ^ right),
        "&" => Some(left & right),
        "|" => Some(left | right),
        _ => None,
    }
}

// Only source-backed C32 unsigned-to-unsigned conversions are identities.
// A no-op cast has explicit type tokens; an implicit rank conversion shares
// its operand's span. Physical source preflight authenticates both forms.
fn unsigned_identity_cast_shape(cast: &Node, operand: &Node) -> bool {
    cast.type_name.as_deref() == Some("u32")
        && operand.type_name.as_deref() == Some("u32")
        && bare_cast_metadata(cast)
        && matches!(cast.operation.as_deref(), Some("integral-cast" | "no-op"))
        && span_within(&cast.span, &operand.span)
        && cast.span.end == operand.span.end
        && (cast.operation.as_deref() != Some("no-op")
            || cast.span.begin != operand.span.begin)
}

// Only a proven i32 Boolean subtree can acquire this conversion. Explicit
// prefixes require the source-token preflight; JSON-only callers may still
// use the original implicit conversion with an identical operand span.
fn unsigned_boolean_cast_shape(
    cast: &Node,
    predicate: &Node,
    source_authenticated: bool,
) -> bool {
    typed_operator(cast, "integral-cast")
        && predicate.type_name.as_deref() == Some("i32")
        && span_within(&cast.span, &predicate.span)
        && cast.span.end == predicate.span.end
        && (source_authenticated || cast.span == predicate.span)
}

// The source-token preflight verifies the complete explicit signed type
// spelling. No arbitrary i32 arithmetic or unsigned-to-signed conversion
// is introduced by this identity over an independently proven Boolean.
fn signed_boolean_cast_shape(cast: &Node, predicate: &Node) -> bool {
    clean_i32_operator(cast)
        && predicate.type_name.as_deref() == Some("i32")
        && matches!(cast.operation.as_deref(), Some("integral-cast" | "no-op"))
        && span_within(&cast.span, &predicate.span)
        && cast.span.begin.byte < predicate.span.begin.byte
        && cast.span.end == predicate.span.end
}

/// An implicit C integral conversion must not hide side effects or unrelated
/// Clang fields. Its evaluated value is checked separately against the leaf.
const fn bare_cast_metadata(node: &Node) -> bool {
    node.name.is_none()
        && node.reference.is_none()
        && node.literal.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
}

/// The i32 leaf is solely a normalized integer literal, not a symbol or cast.
const fn bare_literal_metadata(node: &Node) -> bool {
    node.name.is_none()
        && node.reference.is_none()
        && node.operation.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
}

/// No expression metadata beyond a single exact integer result category.
const fn bare_typed_node(node: &Node) -> bool {
    node.name.is_none()
        && node.reference.is_none()
        && node.operation.is_none()
        && node.constant_integer.is_none()
        && node.literal.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
}

fn typed_bounded_loop_comparison(
    node: &Node,
    counter: &Node,
    bound: &Node,
) -> bool {
    // This bounded source shape admits one ASCII space on either side of
    // the comparison token. In particular, a forged `<=` -> `<` or `>` ->
    // `>=` AST mutation cannot change the trip count while reusing the
    // same token geometry. Other whitespace spellings fail closed.
    let separator = match node.operation.as_deref() {
        Some("<" | ">") => 3,
        Some("<=" | ">=" | "!=") => 4,
        _ => return false,
    };
    bound.span.begin.byte.checked_sub(counter.span.end.byte) == Some(separator)
        && bound.span.begin.column.checked_sub(counter.span.end.column)
            == Some(separator)
        && node.span.begin.line == counter.span.end.line
        && counter.span.end.line == bound.span.begin.line
        && node.type_name.as_deref() == Some("i32")
        && node.name.is_none()
        && node.reference.is_none()
        && node.constant_integer.is_none()
        && node.literal.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
}

/// Accept no extraneous metadata on an i32 unary or binary operator.
fn clean_i32_operator(node: &Node) -> bool {
    node.type_name.as_deref() == Some("i32")
        && node.operation.is_some()
        && node.name.is_none()
        && node.reference.is_none()
        && node.constant_integer.is_none()
        && node.literal.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
}

/// Compare source-backed unsigned operands. C comparison results are `int`,
/// but both checked operands retain their unsigned type and value.
fn checked_condition_comparison(
    node: &Node,
    left: u32,
    right: u32,
) -> Option<bool> {
    if !clean_i32_operator(node) {
        return None;
    }
    Some(match node.operation.as_deref()? {
        "==" => left == right,
        "!=" => left != right,
        "<" => left < right,
        "<=" => left <= right,
        ">" => left > right,
        ">=" => left >= right,
        _ => return None,
    })
}

/// A plain Clang local read/write occupies exactly its source identifier
/// width. This is necessary but cannot recover the spelling from a JSON-only
/// artifact; same-width forged names need upstream source-digest validation.
fn source_name_span(reference: &Node, name: &str) -> bool {
    reference.span.begin.line == reference.span.end.line
        && reference
            .span
            .end
            .byte
            .checked_sub(reference.span.begin.byte)
            == u32::try_from(name.len()).ok()
        && reference
            .span
            .end
            .column
            .checked_sub(reference.span.begin.column)
            == u32::try_from(name.len()).ok()
}

fn symbol_location(declaration: &Node, name: &str, symbol: &str) -> bool {
    let Some((reference_name, offset_text)) = symbol.rsplit_once('@') else {
        return false;
    };
    let Ok(offset) = offset_text.parse::<u32>() else {
        return false;
    };
    !name.is_empty()
        && reference_name == name
        && offset >= declaration.span.begin.byte
        && offset
            .checked_add(u32::try_from(name.len()).unwrap_or(u32::MAX))
            .is_some_and(|end| end <= declaration.span.end.byte)
}

/// Re-admit the two exact pinned-Clang `putchar` argument shapes.
/// A parenthesized unsigned expression is folded only after every operand,
/// symbol reference and operator is accounted for in the same source tree.
fn checked_argument<'node>(
    flow: &mut Flow<'node>,
    conversion: &Node,
) -> Option<(u8, &'node Node)> {
    match flow.peek()?.kind.as_str() {
        "cast-expression" => {
            let load = flow.take(conversion.id, "cast-expression")?;
            let read =
                flow.take(load.id, "declaration-reference-expression")?;
            if !typed_operator(load, "lvalue-to-rvalue")
                || !span_within(&conversion.span, &load.span)
                || !span_within(&load.span, &read.span)
                || load.span != read.span
                || conversion.span.end.byte != load.span.end.byte
                || load.span.begin.byte < conversion.span.begin.byte
                || load
                    .span
                    .begin
                    .byte
                    .checked_sub(conversion.span.begin.byte)
                    .is_none_or(|width| width > MAX_EXPLICIT_CAST_PREFIX_BYTES)
            {
                return None;
            }
            let (value, source) = flow.referenced(read)?;
            Some((u8::try_from(value).ok()?, source))
        },
        "parenthesized-expression" => {
            let grouped =
                flow.take(conversion.id, "parenthesized-expression")?;
            let (byte, expression) = flow.expression(grouped.id, 0)?;
            if !bare_typed_node(grouped)
                || grouped.type_name.as_deref() != Some("u32")
                || !span_within(&conversion.span, &grouped.span)
                || !span_within(&grouped.span, &expression.span)
                || conversion.span.begin.byte >= grouped.span.begin.byte
                || grouped.span.begin.byte >= expression.span.begin.byte
                || expression.span.end.byte >= grouped.span.end.byte
                || grouped.span.end.byte != conversion.span.end.byte
            {
                return None;
            }
            Some((u8::try_from(byte).ok()?, expression))
        },
        _ => None,
    }
}

/// Admit one source-proven call, including its replay in a bounded loop.
fn checked_call<'node>(
    flow: &mut Flow<'node>,
    body: &Node,
    last_end: u32,
) -> Option<OutputCall<'node>> {
    let call = flow.take(body.id, "call-expression")?;
    let cast = flow.take(call.id, "cast-expression")?;
    let callee = flow.take(cast.id, "declaration-reference-expression")?;
    let conversion = flow.take(call.id, "cast-expression")?;
    if call.type_name.as_deref() != Some("i32")
        || call.reference.as_deref() != Some("external:putchar")
        || call.name.is_some()
        || call.operation.is_some()
        || cast.type_name.as_deref() != Some("ptr(fn(i32)->i32)")
        || callee.type_name.as_deref() != Some("fn(i32)->i32")
        || callee.reference.as_deref() != Some("external:putchar")
        || conversion.type_name.as_deref() != Some("i32")
        || cast.operation.as_deref() != Some("function-to-pointer")
        || conversion.operation.as_deref() != Some("integral-cast")
        || !span_within(&body.span, &call.span)
        || !span_within(&call.span, &cast.span)
        || !span_within(&cast.span, &callee.span)
        || !span_within(&call.span, &conversion.span)
        || call.span.begin.line != cast.span.begin.line
        || call.span.begin.column != cast.span.begin.column
        || call.span.end.line != conversion.span.end.line
        || call.span.end.byte.checked_sub(conversion.span.end.byte)
            != call.span.end.column.checked_sub(conversion.span.end.column)
        || call
            .span
            .end
            .byte
            .checked_sub(conversion.span.end.byte)
            .is_none_or(|width| {
                width == 0 || width > MAX_EXPLICIT_CAST_PREFIX_BYTES
            })
        || last_end > call.span.begin.byte
    {
        return None;
    }
    for node in [call, cast, callee, conversion] {
        if node.constant_integer.is_some()
            || node.literal.is_some()
            || node.definition.is_some()
            || node.inline_specified.is_some()
            || node.linkage.is_some()
            || node.storage_class.is_some()
            || node.storage_duration.is_some()
            || node.name.is_some()
        {
            return None;
        }
    }
    if cast.reference.is_some()
        || conversion.reference.is_some()
        || callee.operation.is_some()
        || cast.span != callee.span
        || call.span.begin.byte != cast.span.begin.byte
        || conversion.span.begin.byte <= callee.span.end.byte
        || conversion.span.end.byte >= call.span.end.byte
    {
        return None;
    }
    let (byte, source) = checked_argument(flow, conversion)?;
    Some(OutputCall { byte, call, source })
}

/// Project multiple automatic locals only when every source effect is proven.
///
/// # Errors
///
/// Rejects incomplete Clang trees, aliases, control flow, unbounded unsigned
/// arithmetic, extra calls, and any unsupported operation before publishing IR.
#[expect(
    clippy::too_many_lines,
    reason = "closed multi-local preorder proof"
)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed sibling projection"
)]
pub(super) fn canonical_multi_local_output(
    bytes: &[u8],
    source_authenticated: bool,
) -> Result<super::CanonicalGuestProjection, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > super::MAX_FRONTEND_JSON_BYTES {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if input.schema_version != 1
        || input.identity != super::EXPECTED_ARTIFACT
        || input.profile.abi_id != super::EXPECTED_ABI
        || input.profile.target_profile != super::EXPECTED_PROFILE
        || input.clang.version != "22.1.8"
        || input.clang.target != "wasm32-unknown-unknown"
        || input.clang.language != "c23"
        || input.source.id.is_empty()
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let [function, body, ..] = input.nodes.as_slice() else {
        return Err(FrontendJsonError::Unsupported);
    };
    if !correct_node(function, 1, 0, "function-declaration")
        || function.name.as_deref().is_none_or(str::is_empty)
        || function.type_name.as_deref() != Some("fn()->void")
        || function.definition.as_deref() != Some("definition")
        || function.inline_specified != Some(false)
        || function.linkage.as_deref() != Some("external")
        || function.storage_class.as_deref() != Some("none")
        || function.reference.is_some()
        || function.operation.is_some()
        || function.constant_integer.is_some()
        || function.literal.is_some()
        || function.storage_duration.is_some()
        || !correct_node(body, 2, 1, "compound-statement")
        || !clean(body)
        || !span_within(&function.span, &body.span)
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let mut flow = Flow {
        do_depth: 0,
        locals: Vec::new(),
        loop_counters: Vec::new(),
        loop_exit: None,
        nodes: &input.nodes,
        outputs: Vec::new(),
        position: 2,
        return_node: None,
        source_authenticated,
        switch_depth: 0,
        while_depth: 0,
    };
    let mut last_end = body.span.begin.byte;
    let mut remaining_writes = MAX_WRITES;
    while remaining_writes > 0 {
        let Some(node) = flow.peek() else {
            break;
        };
        match node.kind.as_str() {
            "declaration-statement" => {
                let (end, _source) = flow
                    .declaration(body, last_end)
                    .ok_or(FrontendJsonError::Unsupported)?;
                last_end = end;
            },
            "binary-expression" | "compound-assignment-expression" => {
                let (end, _source) = flow
                    .sequenced_writes(body, last_end, 0)
                    .ok_or(FrontendJsonError::Unsupported)?;
                last_end = end;
            },
            "unary-expression" => {
                last_end = flow
                    .standalone_step(body, last_end)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            "switch-statement" => {
                last_end = flow
                    .static_switch(body, last_end)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            "for-statement" => {
                last_end = flow
                    .static_for(body, last_end)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            "while-statement" => {
                last_end = flow
                    .static_while(body, last_end)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            "do-statement" => {
                last_end = flow
                    .static_do_while(body, last_end)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            "compound-statement" => {
                last_end = flow
                    .scoped_lexical_body(body, last_end, 0)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            "if-statement" if remaining_writes >= 2 => {
                last_end = flow
                    .conditional(body, last_end, 0)
                    .ok_or(FrontendJsonError::Unsupported)?;
                remaining_writes = remaining_writes
                    .checked_sub(1)
                    .ok_or(FrontendJsonError::Unsupported)?;
            },
            _ => break,
        }
        remaining_writes = remaining_writes
            .checked_sub(1)
            .ok_or(FrontendJsonError::Unsupported)?;
        if flow.loop_exit == Some(LoopExit::Return) {
            break;
        }
    }
    if flow.locals.len() < 2 {
        return Err(FrontendJsonError::Unsupported);
    }
    if flow.outputs.is_empty()
        || flow
            .peek()
            .is_some_and(|node| node.kind == "call-expression")
    {
        let output = checked_call(&mut flow, body, last_end)
            .ok_or(FrontendJsonError::Unsupported)?;
        last_end = output.call.span.end.byte;
        flow.outputs.push(output);
    }
    let returned = if flow.loop_exit == Some(LoopExit::Return) {
        if flow.peek().is_some() {
            return Err(FrontendJsonError::Unsupported);
        }
        flow.return_node
    } else if flow.peek().is_some() {
        let node = flow
            .take(body.id, "return-statement")
            .ok_or(FrontendJsonError::Unsupported)?;
        if !clean(node)
            || !span_within(&body.span, &node.span)
            || last_end > node.span.begin.byte
        {
            return Err(FrontendJsonError::Unsupported);
        }
        Some(node)
    } else {
        None
    };
    if flow.peek().is_some() {
        return Err(FrontendJsonError::Unsupported);
    }
    let proven: Vec<_> = flow
        .outputs
        .iter()
        .map(
            |output| super::local_initialized_output::ProvenLocalOutput {
                body,
                byte: output.byte,
                call: output.call,
                function,
                returned,
                source: output.source,
            },
        )
        .collect();
    emit_verified_local_bytes(&input, &proven)
}
