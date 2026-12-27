//! Runs the Tower's STL subset from program text.
//!
//! Written from the STL rules alone, so that it can check generated programs:
//! it shares no evaluation code with the automaton or the generator.

use std::time::Duration;

use super::{BITS_PER_AREA, GROUP_BYTES, MAX_NESTING, SCAN_PERIOD, TIMERS};

/// Why a program was rejected. `group` is the index of the offending Logic group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StlError {
    /// A line outside the subset, or with an operand the board does not have.
    UnknownInstruction { group: usize, line: String },
    /// A `)` with no `(`, or a `(` still open at an assignment or group end.
    UnbalancedParentheses { group: usize },
    /// More than [`MAX_NESTING`](super::MAX_NESTING) open parentheses.
    NestedTooDeeply { group: usize },
    AssignmentToInput { group: usize },
    /// An `SD` with no `L` before it to give its time.
    MissingTimerTime { group: usize },
    /// More than [`GROUP_BYTES`](super::GROUP_BYTES) bytes.
    GroupTooLong { group: usize, bytes: usize },
}

#[derive(Debug, Clone, Copy)]
enum Area {
    Input,
    Output,
    Memory,
}

#[derive(Debug, Clone, Copy)]
enum Operand {
    Bit(Area, usize),
    Timer(usize),
}

#[derive(Debug, Clone, Copy)]
enum Logic {
    And,
    Or,
}

#[derive(Debug, Clone, Copy)]
enum Instruction {
    /// `A`, `AN`, `O`, `ON`
    Combine { logic: Logic, negated: bool, operand: Operand },
    /// `A(`, `O(`
    Open(Logic),
    /// `)`
    Close,
    /// `=`
    Assign(Area, usize),
    /// `L W#2#n`, a time in whole seconds
    LoadTime(Duration),
    /// `SD T<n>`
    OnDelay(usize),
}

#[derive(Debug, Clone, Copy, Default)]
struct Timer {
    /// Time since the first scan that saw the input true; `None` while false.
    elapsed: Option<Duration>,
    preset: Duration,
    done: bool,
}

/// The result of logic operation and the status that goes with it.
#[derive(Debug, Clone, Copy)]
struct Status {
    rlo: bool,
    /// The next logic instruction starts a new logic string.
    first: bool,
}

impl Status {
    const START: Status = Status { rlo: false, first: true };

    fn combine(self, logic: Logic, value: bool) -> Status {
        let rlo = match logic {
            _ if self.first => value,
            Logic::And => self.rlo && value,
            Logic::Or => self.rlo || value,
        };
        Status { rlo, first: false }
    }
}

/// A simulated Tower: a loaded program and its board state.
#[derive(Debug, Clone)]
pub struct TowerSim {
    program: Vec<Instruction>,
    inputs: [bool; BITS_PER_AREA],
    outputs: [bool; BITS_PER_AREA],
    memory: [bool; BITS_PER_AREA],
    timers: [Timer; TIMERS],
}

impl TowerSim {
    /// Loads the text of the Logic groups, which run in order as one program.
    /// Everything starts false.
    pub fn load(groups: &[&str]) -> Result<Self, StlError> {
        let program = compile(groups)?;
        Ok(Self {
            program,
            inputs: [false; BITS_PER_AREA],
            outputs: [false; BITS_PER_AREA],
            memory: [false; BITS_PER_AREA],
            timers: [Timer::default(); TIMERS],
        })
    }

    /// Sets an input such as `I0.0`, seen from the next scan.
    ///
    /// Panics if `address` is not an input.
    pub fn set_input(&mut self, address: &str, value: bool) {
        match parse_operand(address) {
            Some(Operand::Bit(Area::Input, index)) => self.inputs[index] = value,
            _ => panic!("not an input address: {address}"),
        }
    }

    /// Runs the whole scans that fit in `duration`; any remainder is dropped.
    pub fn advance(&mut self, duration: Duration) {
        for _ in 0..duration.as_nanos() / SCAN_PERIOD.as_nanos() {
            self.scan();
        }
    }

    /// Reads an output such as `Q0.0`.
    ///
    /// Panics if `address` is not an output.
    pub fn output(&self, address: &str) -> bool {
        match parse_operand(address) {
            Some(Operand::Bit(Area::Output, index)) => self.outputs[index],
            _ => panic!("not an output address: {address}"),
        }
    }

    fn scan(&mut self) {
        // A running timer has been timing for one more scan.
        for timer in &mut self.timers {
            if let Some(elapsed) = &mut timer.elapsed {
                *elapsed = elapsed.saturating_add(SCAN_PERIOD).min(timer.preset);
            }
        }
        let mut status = Status::START;
        let mut enclosing: Vec<(Logic, Status)> = Vec::new();
        let mut loaded = Duration::ZERO;
        for index in 0..self.program.len() {
            match self.program[index] {
                Instruction::Combine { logic, negated, operand } => {
                    status = status.combine(logic, self.read(operand) != negated);
                }
                Instruction::Open(logic) => {
                    enclosing.push((logic, status));
                    status = Status::START;
                }
                Instruction::Close => {
                    let (logic, outer) = enclosing.pop().expect("balanced when loaded");
                    status = outer.combine(logic, status.rlo);
                }
                Instruction::Assign(area, bit) => {
                    let bits = match area {
                        Area::Input => &mut self.inputs,
                        Area::Output => &mut self.outputs,
                        Area::Memory => &mut self.memory,
                    };
                    bits[bit] = status.rlo;
                    status.first = true;
                }
                Instruction::LoadTime(time) => loaded = time,
                Instruction::OnDelay(number) => {
                    let timer = &mut self.timers[number];
                    if !status.rlo {
                        timer.elapsed = None;
                    } else if timer.elapsed.is_none() {
                        timer.elapsed = Some(Duration::ZERO);
                        timer.preset = loaded;
                    }
                    timer.done = timer.elapsed.is_some_and(|elapsed| elapsed >= timer.preset);
                    status.first = true;
                }
            }
        }
    }

    fn read(&self, operand: Operand) -> bool {
        match operand {
            Operand::Bit(Area::Input, bit) => self.inputs[bit],
            Operand::Bit(Area::Output, bit) => self.outputs[bit],
            Operand::Bit(Area::Memory, bit) => self.memory[bit],
            Operand::Timer(number) => self.timers[number].done,
        }
    }
}

/// Parses the groups into one program, rejecting what the board could not run.
fn compile(groups: &[&str]) -> Result<Vec<Instruction>, StlError> {
    let mut program = Vec::new();
    let mut time_loaded = false;
    for (group, text) in groups.iter().enumerate() {
        if text.len() > GROUP_BYTES {
            return Err(StlError::GroupTooLong { group, bytes: text.len() });
        }
        // Each group ends after a complete statement, so none is left open.
        let mut depth = 0;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let instruction = parse(line).ok_or_else(|| StlError::UnknownInstruction {
                group,
                line: line.to_string(),
            })?;
            match instruction {
                Instruction::Open(_) => {
                    depth += 1;
                    if depth > MAX_NESTING {
                        return Err(StlError::NestedTooDeeply { group });
                    }
                }
                Instruction::Close if depth == 0 => {
                    return Err(StlError::UnbalancedParentheses { group });
                }
                Instruction::Close => depth -= 1,
                Instruction::Assign(Area::Input, _) => {
                    return Err(StlError::AssignmentToInput { group });
                }
                Instruction::Assign(..) | Instruction::OnDelay(_) if depth > 0 => {
                    return Err(StlError::UnbalancedParentheses { group });
                }
                Instruction::LoadTime(_) => time_loaded = true,
                Instruction::OnDelay(_) if !time_loaded => {
                    return Err(StlError::MissingTimerTime { group });
                }
                _ => {}
            }
            program.push(instruction);
        }
        if depth > 0 {
            return Err(StlError::UnbalancedParentheses { group });
        }
    }
    Ok(program)
}

fn parse(line: &str) -> Option<Instruction> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let combine = |logic, negated, operand| {
        Some(Instruction::Combine { logic, negated, operand: parse_operand(operand)? })
    };
    match tokens[..] {
        ["A", operand] => combine(Logic::And, false, operand),
        ["AN", operand] => combine(Logic::And, true, operand),
        ["O", operand] => combine(Logic::Or, false, operand),
        ["ON", operand] => combine(Logic::Or, true, operand),
        ["A("] => Some(Instruction::Open(Logic::And)),
        ["O("] => Some(Instruction::Open(Logic::Or)),
        [")"] => Some(Instruction::Close),
        ["=", operand] => match parse_operand(operand)? {
            Operand::Bit(area, bit) => Some(Instruction::Assign(area, bit)),
            Operand::Timer(_) => None,
        },
        ["L", time] => {
            let seconds = parse_number(time.strip_prefix("W#2#")?, 1000)?;
            Some(Instruction::LoadTime(Duration::from_secs(seconds as u64)))
        }
        ["SD", operand] => match parse_operand(operand)? {
            Operand::Timer(number) => Some(Instruction::OnDelay(number)),
            Operand::Bit(..) => None,
        },
        _ => None,
    }
}

/// `I<byte>.<bit>`, `Q<byte>.<bit>`, `M<byte>.<bit>` or `T<n>`.
fn parse_operand(text: &str) -> Option<Operand> {
    if let Some(number) = text.strip_prefix('T') {
        return parse_number(number, TIMERS).map(Operand::Timer);
    }
    let area = match text.chars().next()? {
        'I' => Area::Input,
        'Q' => Area::Output,
        'M' => Area::Memory,
        _ => return None,
    };
    let (byte, bit) = text[1..].split_once('.')?;
    let index = parse_number(byte, BITS_PER_AREA / 8)? * 8 + parse_number(bit, 8)?;
    Some(Operand::Bit(area, index))
}

/// Decimal digits only, below `limit`.
fn parse_number(text: &str, limit: usize) -> Option<usize> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|number| *number < limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three-block APB sample from the engine contract.
    const SAMPLE: &str = "A I0.0\nA I0.1\nA I0.2\nL W#2#5\nSD T0\n\
A(\nO M0.0\nO(\nA M0.2\nAN I0.0\nA I0.1\nA I0.2\n)\n)\nAN T0\n= M0.0\n\
A(\nO M0.1\nO(\nA M0.2\nAN I0.2\nA I0.0\nA I0.1\n)\n)\nAN T0\n= M0.1\n\
A T0\n= M0.2\n\
O M0.2\nO M0.0\n= Q0.0\n\
O M0.2\nO M0.1\n= Q0.1\n";

    const SCAN: Duration = Duration::from_millis(20);
    const DELAY: Duration = Duration::from_secs(5);

    fn occupy(sim: &mut TowerSim, blocks_clear: [bool; 3]) {
        for (address, clear) in ["I0.0", "I0.1", "I0.2"].iter().zip(blocks_clear) {
            sim.set_input(address, clear);
        }
        sim.advance(SCAN);
    }

    fn permitted(sim: &TowerSim) -> (bool, bool) {
        (sim.output("Q0.0"), sim.output("Q0.1"))
    }

    #[test]
    fn sample_program_holds_the_opposing_direction_until_the_section_is_released() {
        let split = SAMPLE.find("A(").unwrap();
        for groups in [vec![SAMPLE], vec![&SAMPLE[..split], &SAMPLE[split..]]] {
            let mut sim = TowerSim::load(&groups).unwrap();
            sim.advance(DELAY);
            assert_eq!(permitted(&sim), (false, false), "start-up is held");

            occupy(&mut sim, [true, true, true]);
            sim.advance(DELAY - SCAN);
            assert_eq!(permitted(&sim), (false, false));
            sim.advance(SCAN);
            assert_eq!(permitted(&sim), (true, true));

            // Eastbound: enters at the west block and leaves past the east one.
            for blocks in [
                [false, true, true],
                [false, false, true],
                [true, false, true],
                [true, false, false],
                [true, true, false],
                [true, true, true],
            ] {
                occupy(&mut sim, blocks);
                assert_eq!(permitted(&sim), (true, false), "blocks {blocks:?}");
            }
            sim.advance(DELAY - SCAN);
            assert_eq!(permitted(&sim), (true, false));
            sim.advance(SCAN);
            assert_eq!(permitted(&sim), (true, true));
        }
    }

    #[test]
    fn on_delay_timer_needs_its_input_to_stay_true() {
        let mut sim = TowerSim::load(&["A I0.0\nL W#2#1\nSD T3\nA T3\n= Q0.0"]).unwrap();
        sim.set_input("I0.0", true);
        sim.advance(Duration::from_secs(1));
        assert!(!sim.output("Q0.0"), "the first true scan's 20 ms does not count");
        sim.advance(SCAN);
        assert!(sim.output("Q0.0"));

        sim.set_input("I0.0", false);
        sim.advance(SCAN);
        assert!(!sim.output("Q0.0"));

        sim.set_input("I0.0", true);
        sim.advance(Duration::from_secs(1));
        assert!(!sim.output("Q0.0"), "the time starts over");
    }

    #[test]
    fn load_rejects_programs_the_board_could_not_run_as_written() {
        use StlError::*;
        let unknown = |line: &str| UnknownInstruction { group: 0, line: line.to_string() };
        let nested = |depth: usize| {
            format!("{}A I0.0\n{}= Q0.0", "A(\n".repeat(depth), ")\n".repeat(depth))
        };
        let sized = |bytes: usize| format!("A I0.0\n= Q0.0{}", "\n".repeat(bytes - 13));
        for line in ["X I0.0", "O", "AN( I0.0", "A I0.8", "A I16.0", "A T64", "L W#1#5", "= T0"] {
            assert_eq!(TowerSim::load(&[line]).err(), Some(unknown(line)), "{line}");
        }
        for text in ["A(\nA I0.0\n= Q0.0", "A I0.0\n)\n= Q0.0", "A(\nA I0.0"] {
            assert_eq!(
                TowerSim::load(&[text]).err(),
                Some(UnbalancedParentheses { group: 0 }),
                "{text:?}"
            );
        }
        assert_eq!(
            TowerSim::load(&["", &nested(8)]).err(),
            Some(NestedTooDeeply { group: 1 })
        );
        assert!(TowerSim::load(&[&nested(7)]).is_ok());
        assert_eq!(
            TowerSim::load(&["A I0.0\n= I0.1"]).err(),
            Some(AssignmentToInput { group: 0 })
        );
        assert_eq!(
            TowerSim::load(&["A I0.0\nSD T0"]).err(),
            Some(MissingTimerTime { group: 0 })
        );
        assert_eq!(
            TowerSim::load(&[&sized(256)]).err(),
            Some(GroupTooLong { group: 0, bytes: 256 })
        );
        assert!(TowerSim::load(&[&sized(255)]).is_ok());
    }
}
