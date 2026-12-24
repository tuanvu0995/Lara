//! The progress line. It stands for steps of a load that have happened, as the hub reports them: it never
//! moves on a timer, and it stays where it is while nothing new happens.

/// The steps of a load, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// No load is running.
    #[default]
    Idle,
    /// The page was asked for.
    Requested,
    /// The engine began to fetch it.
    Started,
    /// An answer arrived and the page is being built.
    Committed,
    /// The new page has painted and is still loading what belongs to it.
    Painted,
}

impl Step {
    /// The width of the line.
    pub fn percent(self) -> i32 {
        match self {
            Step::Idle => 0,
            Step::Requested => 10,
            Step::Started => 30,
            Step::Committed => 60,
            Step::Painted => 85,
        }
    }

    /// Takes a later step; an earlier one that is reported late changes nothing.
    pub fn advance(&mut self, to: Step) {
        *self = (*self).max(to);
    }

    /// A frame has arrived: it is one of the new page only after the answer.
    pub fn painted(&mut self) {
        if *self >= Step::Committed {
            *self = Step::Painted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Step;

    #[test]
    fn only_moves_forward_on_what_happened() {
        let mut step = Step::Requested;
        step.painted();
        assert_eq!(step, Step::Requested, "the old page painting is no progress");
        step.advance(Step::Committed);
        step.advance(Step::Started);
        assert_eq!(step, Step::Committed);
        step.painted();
        assert_eq!(step.percent(), 85);
    }
}
