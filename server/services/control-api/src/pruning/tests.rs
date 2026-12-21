use pretty_assertions::assert_eq;

use super::{Pruned, summary};

#[test]
fn the_summary_names_every_kind_even_when_nothing_went() {
    assert_eq!(
        summary(&Pruned::default()),
        "removed 0 transcripts, 0 figure rows, 0 reports, 0 spending rows"
    );
    let some = Pruned {
        transcripts: 3,
        figures: 10,
        reports: 1,
        spending: 2,
    };
    assert_eq!(
        summary(&some),
        "removed 3 transcripts, 10 figure rows, 1 reports, 2 spending rows"
    );
}
