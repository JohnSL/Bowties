//! Prints what to enter into a Tower LCC+Q to run Absolute Permissive Block.
//!
//! `cargo run --manifest-path bowties-core/Cargo.toml --example tower_apb [-- N [B]]`
//! where `N` is the number of blocks in the section (default 3) and `B` is a
//! smaller number of bytes of program text to put in each Logic group.

use bowties_core::automaton::tower::generator::generate_within;
use bowties_core::automaton::tower::GROUP_BYTES;
use bowties_core::signaling::apb::{
    apb_automaton, clear_input, permitted_output, Section,
};
use bowties_core::signaling::TravelDirection;

const DEFAULT_BLOCKS: usize = 3;

/// The entry sheet for the number of blocks and the group budget given on the
/// command line, or an error and no program text.
fn entry_sheet(blocks: Option<&str>, group_bytes: Option<&str>) -> Result<String, String> {
    let count: usize = match blocks {
        None => DEFAULT_BLOCKS,
        Some(text) => text
            .parse()
            .map_err(|_| format!("the number of blocks must be a whole number, not '{text}'"))?,
    };
    let group_bytes: usize = match group_bytes {
        None => GROUP_BYTES,
        Some(text) => text
            .parse()
            .ok()
            .filter(|bytes| (1..=GROUP_BYTES).contains(bytes))
            .ok_or_else(|| {
                format!("the bytes per group must be from 1 to {GROUP_BYTES}, not '{text}'")
            })?,
    };
    let block_ids: Vec<String> = (1..=count).map(|n| n.to_string()).collect();
    let automaton = apb_automaton(&Section::new(block_ids.clone())).map_err(|e| e.to_string())?;
    let program =
        generate_within(&automaton, group_bytes).map_err(|e| format!("{count} blocks: {e}"))?;
    let address = |names: &[(String, String)], name: &str| {
        names
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, address)| address.clone())
            .ok_or_else(|| format!("the program has no address for '{name}'"))
    };

    let mut sheet = format!("Tower LCC+Q entry sheet: APB, {count} blocks\n");

    sheet.push_str("\nConditionals: paste each group's text into MultiLine.\n");
    for (index, text) in program.groups.iter().enumerate() {
        sheet.push_str(&format!("\n--- Logic group {} ---\n{text}\n--- end ---\n", index + 1));
    }
    sheet.push_str("\nAll unused Logic groups must be empty.\n");

    sheet.push_str(
        "\nLogic Inputs: for each, enter the detector's CLEAR event in True and its\n\
         OCCUPIED event in False.\n",
    );
    for (index, block_id) in block_ids.iter().enumerate() {
        let end = match index {
            0 => " (west)",
            i if i + 1 == count => " (east)",
            _ => "",
        };
        let input = address(&program.inputs, &clear_input(block_id))?;
        sheet.push_str(&format!("  {input}  block {block_id}{end}\n"));
    }

    sheet.push_str("\nLogic Outputs: note each one's True and False events. False means held.\n");
    for direction in [TravelDirection::Eastward, TravelDirection::Westward] {
        let name = permitted_output(&direction);
        let output = address(&program.outputs, name)?;
        sheet.push_str(&format!("  {output}  {name}\n"));
    }

    sheet.push_str("\nReboot the board, then refresh Syntax Messages and confirm no errors.\n");
    Ok(sheet)
}

fn main() {
    let mut args = std::env::args().skip(1);
    match entry_sheet(args.next().as_deref(), args.next().as_deref()) {
        Ok(sheet) => print!("{sheet}"),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_holds_everything_needed_to_enter_the_program() {
        let sheet = entry_sheet(None, None).unwrap();

        // The program, as whole lines ready to paste.
        assert!(sheet.contains("\nA I0.0\nA I0.1\nA I0.2\nL W#2#5\nSD T0\n"));
        assert!(sheet.contains("\n= Q0.1\n"));
        assert!(sheet.contains("I0.0  block 1 (west)\n"));
        assert!(sheet.contains("I0.1  block 2\n"));
        assert!(sheet.contains("I0.2  block 3 (east)\n"));
        assert!(!sheet.contains("I0.3"));
        assert!(sheet.contains("CLEAR event in True"));
        assert!(sheet.contains("OCCUPIED event in False"));
        assert!(sheet.contains("Q0.0  eastward permitted\n"));
        assert!(sheet.contains("Q0.1  westward permitted\n"));
        assert!(sheet.contains("False means held"));
        assert!(sheet.contains("unused Logic groups must be empty"));
        assert!(sheet.contains("Reboot"));
        assert!(sheet.contains("Syntax Messages"));
        assert_eq!(entry_sheet(Some("3"), None).unwrap(), sheet);
    }

    #[test]
    fn a_group_budget_splits_the_program_and_is_checked() {
        let whole = entry_sheet(Some("4"), None).unwrap();
        assert!(!whole.contains("Logic group 2"), "{whole}");

        let split = entry_sheet(Some("4"), Some("150")).unwrap();
        assert!(split.contains("--- Logic group 1 ---\nA I0.0\n"), "{split}");
        assert!(split.contains("--- Logic group 2 ---\n"), "{split}");
        assert_eq!(entry_sheet(Some("4"), Some("255")).unwrap(), whole);
        assert!(entry_sheet(Some("8"), None).unwrap().contains("Logic group 2"));

        for budget in ["0", "256", "-1", "many"] {
            let error = entry_sheet(Some("4"), Some(budget)).unwrap_err();
            assert!(error.contains("from 1 to 255"), "{error}");
            assert!(error.contains(budget), "{error}");
            assert!(!error.contains("I0.0"), "{error}");
        }
    }

    #[test]
    fn a_section_that_cannot_be_entered_gives_only_an_error() {
        let too_big = entry_sheet(Some("40"), None).unwrap_err();
        assert!(too_big.contains("bytes in one statement"), "{too_big}");
        assert!(too_big.contains("over the limit"), "{too_big}");
        assert!(!too_big.contains("I0.0"), "{too_big}");

        assert!(entry_sheet(Some("1"), None).unwrap_err().contains("at least two"));
        assert!(entry_sheet(Some("four"), None).unwrap_err().contains("four"));
    }
}
