//! The changes made to a file being edited, which undoing and redoing go back and forth through.

use super::text::Edit;

use insh_api::Position;

use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The changes made to a file being edited.
///
/// Undoing is done for each cursor on its own: it takes back the last change made by the cursor
/// undoing, whatever any other cursor has changed since. The edits of that change are moved past
/// the changes made after it, and those are moved back over it, so that everything left in the
/// history stays lined up with the text. A change which was edited over since cannot be taken back
/// that way, and is refused instead.
#[derive(Debug, TypedBuilder)]
pub struct History {
    /// The changes which have been made, the last made last.
    #[builder(setter(skip), default)]
    done: Vec<Change>,
    /// The changes which have been undone, the last undone last.
    #[builder(setter(skip), default)]
    undone: Vec<Undone>,
    /// The edits made by the key being handled.
    #[builder(setter(skip), default)]
    pending: Vec<Step>,
    /// The cursor which is typing text in, whose last change is still being added to.
    #[builder(setter(skip), default)]
    open: Option<Uuid>,
    /// How many changes had been made when the file was last written, which is nothing once
    /// undoing and redoing can no longer get back to it.
    #[builder(setter(skip), default = Some(0))]
    written: Option<usize>,
    /// Which text there is now.
    ///
    /// NOTE: A change can only be redone onto the text it was undone from, and this is what tells
    /// whether the text is still that one.
    #[builder(setter(skip), default)]
    state: u64,
    /// How many texts there have been, which the next one is numbered after.
    #[builder(setter(skip), default)]
    states: u64,
    /// The text there was before the change being undone or redone was.
    #[builder(setter(skip), default)]
    going: Option<u64>,
}

/// Why a change could not be undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overlapped;

impl History {
    /// Take note of an edit made by the key being handled, along with the text it put in or took
    /// out.
    pub fn record(&mut self, edit: Edit, text: String) {
        // NOTE: An edit which put in or took out nothing changed nothing worth undoing.
        if !text.is_empty() {
            self.pending.push(Step { edit, text });
        }
    }

    /// Take the edits made by the key pressed for the cursor as a change, or as more of its last
    /// change while it is typing text in.
    ///
    /// NOTE: Everything typed from going into insert mode until leaving it is the one change, the
    /// same as in vim, unless some other cursor changes the text in the meantime.
    pub fn commit(&mut self, cursor: Uuid, inserting: bool) {
        if !self.pending.is_empty() {
            let steps: Vec<Step> = std::mem::take(&mut self.pending);
            match self.done.last_mut() {
                Some(change) if self.open == Some(cursor) => change.steps.extend(steps),
                _ => {
                    if self
                        .written
                        .is_some_and(|written| written > self.done.len())
                    {
                        self.written = None;
                    }
                    self.undone.clear();
                    self.done.push(Change { cursor, steps });
                }
            }
            self.open = inserting.then_some(cursor);
            self.next_state();
        } else if !inserting && self.open == Some(cursor) {
            self.open = None;
        }
    }

    /// Return the edits which take back the last change made by the cursor, where the text is
    /// now, or nothing when it has made none, taking it as undone.
    ///
    /// The edits are made by whatever is keeping the text, which then says what they were with
    /// [`Self::undid`].
    pub fn undo(&mut self, cursor: Uuid) -> Result<Option<Vec<Step>>, Overlapped> {
        self.open = None;
        let at: usize = match self.done.iter().rposition(|change| change.cursor == cursor) {
            Some(at) => at,
            None => return Ok(None),
        };

        let mut taking: Vec<Step> = self.done[at]
            .steps
            .iter()
            .rev()
            .map(Step::inverse)
            .collect();
        let mut after: Vec<Change> = self.done[at + 1..].to_vec();
        for change in after.iter_mut() {
            for step in change.steps.iter_mut() {
                for taken in taking.iter_mut() {
                    let moved_taken: Step = taken.past(step, false)?;
                    let moved_step: Step = step.past(taken, true)?;
                    *taken = moved_taken;
                    *step = moved_step;
                }
            }
        }

        // NOTE: Taking back the last change of all is the one undo which redoing can come back
        // from to what was written. Any other moves the changes after it, so what was written is
        // never got back to by counting them.
        let last: bool = at + 1 == self.done.len();
        self.done.truncate(at);
        self.done.extend(after);
        if !last && self.written.is_some_and(|written| written > at) {
            self.written = None;
        }
        self.going = Some(self.state);
        return Ok(Some(taking));
    }

    /// Take note of the edits which were made to take back the last change made by the cursor.
    pub fn undid(&mut self, cursor: Uuid, steps: Vec<Step>) {
        let before: u64 = self.going.take().unwrap_or(self.state);
        self.next_state();
        self.undone.push(Undone {
            change: Change { cursor, steps },
            before,
            after: self.state,
        });
    }

    /// Return the edits which make the last change undone by the cursor again, or nothing when
    /// there is none which can be, taking it as made again.
    ///
    /// The edits are made by whatever is keeping the text, which then says what they were with
    /// [`Self::redid`].
    pub fn redo(&mut self, cursor: Uuid) -> Option<Vec<Step>> {
        self.open = None;
        // NOTE: Only a change undone from the text there is now can be made again.
        let at: usize = self
            .undone
            .iter()
            .rposition(|undone| undone.change.cursor == cursor && undone.after == self.state)?;
        let undone: Undone = self.undone.remove(at);

        self.going = Some(undone.before);
        return Some(
            undone
                .change
                .steps
                .iter()
                .rev()
                .map(Step::inverse)
                .collect(),
        );
    }

    /// Take note of the edits which were made to make the last change undone by the cursor again.
    pub fn redid(&mut self, cursor: Uuid, steps: Vec<Step>) {
        self.done.push(Change { cursor, steps });
        match self.going.take() {
            Some(before) => self.state = before,
            None => self.next_state(),
        }
    }

    /// Take note that the file was written.
    pub fn write(&mut self) {
        self.open = None;
        self.written = Some(self.done.len());
    }

    /// Return whether there are changes which have not been written.
    pub fn modified(&self) -> bool {
        return !self.pending.is_empty() || self.written != Some(self.done.len());
    }

    /// Take the text as a new one.
    fn next_state(&mut self) {
        self.states += 1;
        self.state = self.states;
    }
}

/// The edits made with one change, which are undone and redone together.
#[derive(Debug, Clone)]
pub struct Change {
    /// The cursor which made it.
    pub cursor: Uuid,
    /// The edits, the first made first.
    pub steps: Vec<Step>,
}

/// A change which was undone, along with which text it was undone from and to.
#[derive(Debug, Clone)]
struct Undone {
    /// The edits which undid it.
    change: Change,
    /// The text there was before it was undone.
    before: u64,
    /// The text there was once it was undone.
    after: u64,
}

/// One edit, along with the text it put in or took out, which is what it takes to make it again or
/// to take it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The edit.
    pub edit: Edit,
    /// The text it put in or took out.
    pub text: String,
}

impl Step {
    /// Return the edit which takes this one back.
    fn inverse(&self) -> Self {
        let edit: Edit = match self.edit {
            Edit::Inserted { at, end } => Edit::Removed { from: at, to: end },
            Edit::Removed { from, to } => Edit::Inserted { at: from, end: to },
        };
        return Self {
            edit,
            text: self.text.clone(),
        };
    }

    /// Return this edit moved to where it goes once the other one has been made, when the two of
    /// them were made to the same text, or that they overlap.
    ///
    /// NOTE: Of two things put in at the one place, the one which goes first is the one which
    /// comes first, which is this one when it is said to.
    fn past(&self, other: &Step, first: bool) -> Result<Self, Overlapped> {
        let edit: Edit = match (self.edit, other.edit) {
            (Edit::Inserted { at, .. }, Edit::Inserted { at: put, end }) => {
                let at: Position = match at == put && first {
                    true => at,
                    false => Edit::Inserted { at: put, end }.adjust(at),
                };
                Edit::Inserted {
                    at,
                    end: Self::end_of(at, &self.text),
                }
            }
            (Edit::Inserted { at, .. }, Edit::Removed { from, to }) => {
                if from < at && at < to {
                    return Err(Overlapped);
                }
                let at: Position = Edit::Removed { from, to }.adjust(at);
                Edit::Inserted {
                    at,
                    end: Self::end_of(at, &self.text),
                }
            }
            (Edit::Removed { from, to }, Edit::Inserted { at: put, end }) => {
                if from < put && put < to {
                    return Err(Overlapped);
                }
                let inserted: Edit = Edit::Inserted { at: put, end };
                // NOTE: What is put in right where this ends is after it, so the end stays put.
                let to: Position = match to == put {
                    true => to,
                    false => inserted.adjust(to),
                };
                Edit::Removed {
                    from: inserted.adjust(from),
                    to,
                }
            }
            (
                Edit::Removed { from, to },
                Edit::Removed {
                    from: gone,
                    to: until,
                },
            ) => {
                if gone < to && from < until {
                    return Err(Overlapped);
                }
                let removed: Edit = Edit::Removed {
                    from: gone,
                    to: until,
                };
                Edit::Removed {
                    from: removed.adjust(from),
                    to: removed.adjust(to),
                }
            }
        };

        return Ok(Self {
            edit,
            text: self.text.clone(),
        });
    }

    /// Return where the text ends once it is put in at the position.
    fn end_of(at: Position, text: &str) -> Position {
        let lines: Vec<&str> = text.split('\n').collect();
        let last: usize = lines.last().map_or(0, |line| line.chars().count());
        return match lines.len() {
            1 => Position::new(at.line, at.column + last),
            count => Position::new(at.line + count - 1, last),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One cursor.
    const ONE: Uuid = Uuid::from_u128(1);

    /// Another cursor.
    const OTHER: Uuid = Uuid::from_u128(2);

    /// Return the step which puts the text in at the position.
    fn put(line: usize, column: usize, text: &str) -> Step {
        let at: Position = Position::new(line, column);
        Step {
            edit: Edit::Inserted {
                at,
                end: Step::end_of(at, text),
            },
            text: text.to_string(),
        }
    }

    /// Return the step which takes out the text from the position.
    fn take(line: usize, column: usize, text: &str) -> Step {
        let from: Position = Position::new(line, column);
        Step {
            edit: Edit::Removed {
                from,
                to: Step::end_of(from, text),
            },
            text: text.to_string(),
        }
    }

    /// Make a change for the cursor.
    fn change(history: &mut History, cursor: Uuid, step: Step) {
        history.record(step.edit, step.text);
        history.commit(cursor, false);
    }

    /// Undoing takes back the cursor's own change, moved past what another put in before it.
    #[test]
    fn test_undoing_is_done_for_each_cursor() {
        let mut history: History = History::builder().build();
        change(&mut history, ONE, put(0, 5, "abc"));
        change(&mut history, OTHER, put(0, 0, "xy"));

        assert_eq!(history.undo(ONE), Ok(Some(vec![take(0, 7, "abc")])));
    }

    /// A cursor which has made no change has nothing to undo, whatever others have made.
    #[test]
    fn test_nothing_to_undo_for_a_cursor_with_no_changes() {
        let mut history: History = History::builder().build();
        change(&mut history, OTHER, put(0, 0, "xy"));

        assert_eq!(history.undo(ONE), Ok(None));
    }

    /// A change which was edited over since is refused.
    #[test]
    fn test_undoing_a_change_edited_over_is_refused() {
        let mut history: History = History::builder().build();
        change(&mut history, ONE, put(0, 0, "abcd"));
        change(&mut history, OTHER, take(0, 1, "bc"));

        assert_eq!(history.undo(ONE), Err(Overlapped));
    }

    /// The changes made after the one undone are moved back over it, so that they can still be
    /// undone afterwards.
    #[test]
    fn test_later_changes_are_moved_back_over_an_undone_one() {
        let mut history: History = History::builder().build();
        change(&mut history, ONE, put(0, 0, "abc"));
        change(&mut history, OTHER, put(0, 5, "xy"));

        let taking: Vec<Step> = history.undo(ONE).unwrap().unwrap();
        history.undid(ONE, taking);

        assert_eq!(history.undo(OTHER), Ok(Some(vec![take(0, 2, "xy")])));
    }

    /// A change undone is made again where the text is, as long as nothing has changed since.
    #[test]
    fn test_redoing_is_done_for_each_cursor() {
        let mut history: History = History::builder().build();
        change(&mut history, ONE, put(0, 0, "abc"));
        let taking: Vec<Step> = history.undo(ONE).unwrap().unwrap();
        history.undid(ONE, taking);

        assert_eq!(history.redo(OTHER), None);
        assert_eq!(history.redo(ONE), Some(vec![put(0, 0, "abc")]));
    }

    /// A change undone cannot be made again once something else has changed the text.
    #[test]
    fn test_redoing_after_another_change_is_refused() {
        let mut history: History = History::builder().build();
        change(&mut history, ONE, put(0, 0, "abc"));
        let taking: Vec<Step> = history.undo(ONE).unwrap().unwrap();
        history.undid(ONE, taking);

        change(&mut history, OTHER, put(0, 0, "x"));

        assert_eq!(history.redo(ONE), None);
    }

    /// Two things put in at the one place go in the order they were made in either way round.
    #[test]
    fn test_things_put_in_at_the_one_place() {
        let first: Step = put(0, 0, "a");
        let second: Step = put(0, 0, "b");

        assert_eq!(first.past(&second, true), Ok(put(0, 0, "a")));
        assert_eq!(second.past(&first, false), Ok(put(0, 1, "b")));
    }
}
