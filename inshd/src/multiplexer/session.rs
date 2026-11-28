//! A session, the windows in it, and the panes in those.

use std::collections::HashMap;
use std::path::PathBuf;

use super::pane::Pane;
use super::tree::Tree;

use insh_api::{Layout, PaneKind, PaneLayout, Split, Target, Window as WindowSummary};
use rend::{Location, Size};

use typed_builder::TypedBuilder;
use uuid::Uuid;

/// One of the windows of a session.
#[derive(TypedBuilder)]
pub struct Window {
    /// Which window it is.
    #[builder(default = Uuid::new_v4())]
    id: Uuid,
    /// What it is called.
    #[builder(setter(into))]
    name: String,
    /// How the panes in it are arranged.
    tree: Tree,
    /// Which pane what is typed goes to.
    active: Uuid,
    /// The pane which has been made to fill the window, if one has.
    ///
    /// The panes are left arranged the way they were, so putting the window back shows them where
    /// they were before.
    #[builder(default)]
    zoomed: Option<Uuid>,
    /// Whether what is typed goes to every pane of the window at once.
    #[builder(default)]
    synchronized: bool,
    /// The directory a new pane of it starts in, when one has been set.
    #[builder(default)]
    dir: Option<PathBuf>,
}

impl Window {
    /// Return which window it is.
    pub fn id(&self) -> Uuid {
        return self.id;
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return how the panes in it are arranged.
    pub fn tree(&self) -> &Tree {
        return &self.tree;
    }

    /// Return how the panes in it are arranged, to be changed.
    pub fn tree_mut(&mut self) -> &mut Tree {
        return &mut self.tree;
    }

    /// Return which pane what is typed goes to.
    pub fn active(&self) -> Uuid {
        return self.active;
    }

    /// Call it something else.
    pub fn rename(&mut self, name: String) {
        self.name = name;
    }

    /// Send what is typed to the given pane, if it is one of the ones in the window.
    pub fn select(&mut self, pane: Uuid) -> bool {
        if !self.tree.panes().contains(&pane) {
            return false;
        }
        self.active = pane;
        return true;
    }

    /// Return the pane which has been made to fill the window, if one has.
    pub fn zoomed(&self) -> Option<Uuid> {
        // A pane which has gone takes the window back to showing all of them.
        return self.zoomed.filter(|pane| self.tree.panes().contains(pane));
    }

    /// Make the pane fill the window, or put the window back when it already does.
    pub fn zoom(&mut self, pane: Uuid) -> bool {
        if !self.tree.panes().contains(&pane) {
            return false;
        }

        self.zoomed = match self.zoomed() == Some(pane) {
            true => None,
            false => Some(pane),
        };
        // What is typed goes to whichever pane fills the window, since it is the only one shown.
        self.active = pane;

        return true;
    }

    /// Return whether what is typed goes to every pane of the window at once.
    pub fn synchronized(&self) -> bool {
        return self.synchronized;
    }

    /// Send what is typed to every pane of the window at once, or stop.
    pub fn synchronize(&mut self) {
        self.synchronized = !self.synchronized;
    }

    /// Return the directory a new pane of it starts in, when one has been set.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }

    /// Set the directory a new pane of it starts in.
    pub fn set_dir(&mut self, dir: PathBuf) {
        self.dir = Some(dir);
    }
}

/// A session: the windows a client shows and the panes in them.
///
/// The daemon owns this rather than a client, which is what lets a client go away and come back to
/// find the programs in it still running.
#[derive(TypedBuilder)]
pub struct Session {
    /// Which session it is.
    #[builder(default = Uuid::new_v4())]
    id: Uuid,
    /// What it is called.
    #[builder(setter(into))]
    name: String,
    /// Which one it is by the order they were made in, so that a new one is listed after the ones
    /// which were there before it however it is named.
    #[builder(default)]
    made: usize,
    /// The windows of it, in the order they are shown in.
    windows: Vec<Window>,
    /// Which window is being looked at.
    active: Uuid,
    /// The panes of every window of it.
    panes: HashMap<Uuid, Pane>,
    /// How big the smallest of the terminals showing it is, which is how big it is drawn.
    size: Size,
    /// The directory a new pane of a window with none of its own starts in, when one has been set.
    #[builder(default)]
    dir: Option<PathBuf>,
}

impl Session {
    /// How many rows the footer takes up along the bottom of a client.
    pub const FOOTER_ROWS: usize = 1;

    /// Return which session it is.
    pub fn id(&self) -> Uuid {
        return self.id;
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return which one it is by the order they were made in.
    pub fn made(&self) -> usize {
        return self.made;
    }

    /// Call it something else.
    pub fn rename(&mut self, name: String) {
        self.name = name;
    }

    /// Set the directory a new pane of a window with none of its own starts in.
    pub fn set_dir(&mut self, dir: PathBuf) {
        self.dir = Some(dir);
    }

    /// Return the directory a new pane of the window being looked at starts in, when one has been
    /// set for the window or for the session.
    pub fn starting_dir(&self) -> Option<&PathBuf> {
        return self.window().dir().or(self.dir.as_ref());
    }

    /// Return whether the window is one of the ones in the session.
    pub fn has_window(&self, window: &Uuid) -> bool {
        return self.windows.iter().any(|shown| shown.id() == *window);
    }

    /// Return the window the target is, out of the ones in the session.
    pub fn find_window(&self, target: &Target) -> Option<Uuid> {
        return match target {
            Target::Current => Some(self.window().id()),
            Target::Id(window) => self.has_window(window).then_some(*window),
            Target::Named(name) => self
                .windows
                .iter()
                .find(|window| window.name() == name)
                .map(Window::id),
        };
    }

    /// Return the pane the target is, where one named is one of the window being looked at.
    pub fn find_pane(&self, target: &Target) -> Option<Uuid> {
        return match target {
            Target::Current => Some(self.active_pane()),
            Target::Id(pane) => self.has_pane(pane).then_some(*pane),
            Target::Named(name) => {
                let window: &Window = self.window();
                window
                    .tree()
                    .panes()
                    .into_iter()
                    .find(|pane| self.pane_name(window, pane) == *name)
            }
        };
    }

    /// Return what the pane of the window is called, which is its number in the window, counting
    /// from zero the way tmux counts them, when it has not been called anything.
    pub fn pane_name(&self, window: &Window, pane: &Uuid) -> String {
        if let Some(name) = self.panes.get(pane).and_then(Pane::name) {
            return name.to_string();
        }

        return window
            .tree()
            .panes()
            .iter()
            .position(|shown| shown == pane)
            .unwrap_or_default()
            .to_string();
    }

    /// Return every pane of the session, whichever of its windows it is in.
    pub fn pane_ids(&self) -> Vec<Uuid> {
        return self.panes.keys().copied().collect();
    }

    /// Return the given window, to be changed, or the one being looked at when there is none.
    pub fn window_or_active_mut(&mut self, window: Option<&Uuid>) -> &mut Window {
        let which: Option<Uuid> = window
            .copied()
            .filter(|window| self.windows.iter().any(|shown| shown.id() == *window));

        return match which {
            Some(which) => self
                .windows
                .iter_mut()
                .find(|shown| shown.id() == which)
                .unwrap(),
            None => self.window_mut(),
        };
    }

    /// Return the windows.
    pub fn windows(&self) -> &[Window] {
        return &self.windows;
    }

    /// Return how many windows it has.
    pub fn window_count(&self) -> usize {
        return self.windows.len();
    }

    /// Return the window which is being looked at.
    pub fn window(&self) -> &Window {
        return self
            .windows
            .iter()
            .find(|window| window.id() == self.active)
            .unwrap_or(&self.windows[0]);
    }

    /// Return the window which is being looked at, to be changed.
    pub fn window_mut(&mut self) -> &mut Window {
        let active: Uuid = self.window().id();
        return self
            .windows
            .iter_mut()
            .find(|window| window.id() == active)
            .unwrap();
    }

    /// Return the pane what is typed goes to.
    pub fn active_pane(&self) -> Uuid {
        return self.window().active();
    }

    /// Return the panes what is typed goes to, which is every pane of the window when they are
    /// being typed in together and only the one otherwise.
    pub fn typed_in(&self) -> Vec<Uuid> {
        let window: &Window = self.window();

        return match window.synchronized() {
            true => window.tree().panes(),
            false => vec![window.active()],
        };
    }

    /// Return the given pane.
    pub fn pane(&self, pane: &Uuid) -> Option<&Pane> {
        return self.panes.get(pane);
    }

    /// Return the given pane, to be written to.
    pub fn pane_mut(&mut self, pane: &Uuid) -> Option<&mut Pane> {
        return self.panes.get_mut(pane);
    }

    /// Return every pane of it, to be written to.
    pub fn panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        return self.panes.values_mut();
    }

    /// Return whether the pane is one of the ones in the session at all, whichever of its windows
    /// it is in.
    pub fn has_pane(&self, pane: &Uuid) -> bool {
        return self.panes.contains_key(pane);
    }

    /// Return whether the given pane is one of the ones in the window being looked at.
    pub fn is_shown(&self, pane: &Uuid) -> bool {
        return self.window().tree().panes().contains(pane);
    }

    /// Take the pane as being one of the ones in the session.
    pub fn add_pane(&mut self, pane: Pane) {
        self.panes.insert(pane.id(), pane);
    }

    /// Add a window with the one pane in it and look at it.
    pub fn add_window(&mut self, name: String, pane: Pane) {
        let window = Window::builder()
            .name(name)
            .tree(Tree::Pane(pane.id()))
            .active(pane.id())
            .build();

        self.active = window.id();
        self.windows.push(window);
        self.add_pane(pane);
    }

    /// Look at the given window, if it is one of the ones in the session.
    pub fn select_window(&mut self, window: Uuid) -> bool {
        if !self.windows.iter().any(|shown| shown.id() == window) {
            return false;
        }
        self.active = window;
        return true;
    }

    /// Take the pane out of whichever window it is in, closing the window along with it when it
    /// was the last one, and return whether there is anything left of the session.
    pub fn remove_pane(&mut self, pane: &Uuid) -> bool {
        if let Some(mut pane) = self.panes.remove(pane) {
            pane.close();
        }

        let size: Size = self.window_size();
        for window in &mut self.windows {
            // NOTE: What is typed goes to whichever pane is given what the pane had, the way it
            // does in tmux, rather than to the first pane of the window.
            let heir: Option<Uuid> = match window.active() == *pane {
                true => window.tree().heir(pane),
                false => None,
            };

            // NOTE: What the pane had is given to the one beside it a row or a column at a time,
            // so the arrangement is put in the same units as the screen first.
            if window.zoomed().is_none() {
                window.tree_mut().rescale(size);
            }
            window.tree_mut().remove(pane);

            if let Some(heir) = heir {
                window.select(heir);
            }
        }

        // NOTE: A window whose only pane is the one which went has nothing left in it. Taking the
        // pane out of the arrangement cannot do that, because the one pane is the whole of the
        // arrangement and there is nothing for it to collapse into, so the window goes here.
        self.windows
            .retain(|window| !matches!(window.tree(), Tree::Pane(only) if only == pane));

        // A window with no panes left in it is no window at all.
        self.windows
            .retain(|window| !window.tree().panes().is_empty());

        for window in &mut self.windows {
            // Whichever pane what was typed went to may have been the one which went.
            let panes: Vec<Uuid> = window.tree().panes();
            if !panes.contains(&window.active()) {
                window.select(panes[0]);
            }
        }

        if self.windows.is_empty() {
            return false;
        }
        if !self.windows.iter().any(|window| window.id() == self.active) {
            self.active = self.windows[0].id();
        }

        return true;
    }

    /// Take the window out of the session along with every pane in it, and return whether there is
    /// anything left of the session.
    pub fn remove_window(&mut self, window: &Uuid) -> bool {
        let panes: Vec<Uuid> = match self.windows.iter().find(|shown| shown.id() == *window) {
            Some(shown) => shown.tree().panes(),
            None => return !self.windows.is_empty(),
        };

        // NOTE: The window goes along with the last of its panes, so there is nothing to take out
        // of the session once they have all gone.
        let mut left: bool = true;
        for pane in panes {
            left = self.remove_pane(&pane);
        }
        return left;
    }

    /// Ask the program of every pane of it to finish.
    pub fn close(&mut self) {
        for pane in self.panes.values_mut() {
            pane.close();
        }
    }

    /// Change how big the terminal showing it is, and every pane in it along with that.
    pub fn resize(&mut self, size: Size) {
        self.size = size;
        self.fit();
    }

    /// Give every pane of the window being looked at the size the arrangement of them says.
    ///
    /// NOTE: The arrangement itself is left alone. Putting it in the same units as the screen
    /// rounds each part to a whole number of rows or columns, and doing that every time the window
    /// changes size would round the rounding of the size before, until making it small and big
    /// again had moved every line toward the start of the window.
    pub fn fit(&mut self) {
        for layout in self.layouts() {
            if let Some(pane) = self.panes.get_mut(layout.pane()) {
                pane.resize(layout.size());
            }
        }
    }

    /// Put the arrangement of the window being looked at in the same units as the screen, which is
    /// what moving a line by a row or a column, or splitting a pane in two, is worked out in.
    ///
    /// NOTE: This is only done when all of the panes are shown. A pane which has been made to fill
    /// the window is given the whole of it without the arrangement changing, so that the window
    /// goes back to what it was.
    fn rescale(&mut self) {
        if self.window().zoomed().is_none() {
            let size: Size = self.window_size();
            self.window_mut().tree_mut().rescale(size);
        }
    }

    /// Return how big the window being looked at is, which is the whole of the client but for the
    /// footer along the bottom of it.
    pub fn window_size(&self) -> Size {
        let rows: usize = self.size.rows.saturating_sub(Self::FOOTER_ROWS).max(1);
        return Size::new(rows, self.size.columns);
    }

    /// Return where every pane of the window being looked at is, along with what it holds.
    ///
    /// A window with a pane made to fill it has only that pane in it, since the rest of them are
    /// not shown while it does.
    pub fn layouts(&self) -> Vec<PaneLayout> {
        let window: &Window = self.window();

        if let Some(zoomed) = window.zoomed() {
            let kind: PaneKind = self
                .panes
                .get(&zoomed)
                .map_or(PaneKind::Component, Pane::kind);
            let dir: Option<PathBuf> = self.panes.get(&zoomed).and_then(Pane::dir).cloned();
            let component = self.panes.get(&zoomed).and_then(Pane::component).cloned();

            return vec![PaneLayout::builder()
                .pane(zoomed)
                .at(Location::default())
                .size(self.window_size())
                .kind(kind)
                .dir(dir)
                .name(self.pane_name(window, &zoomed))
                .component(component)
                .build()];
        }

        return window
            .tree()
            .layout(Location::default(), self.window_size())
            .into_iter()
            .map(|layout| {
                let kind: PaneKind = self
                    .panes
                    .get(layout.pane())
                    .map_or(PaneKind::Component, Pane::kind);
                let dir: Option<PathBuf> =
                    self.panes.get(layout.pane()).and_then(Pane::dir).cloned();
                let component = self
                    .panes
                    .get(layout.pane())
                    .and_then(Pane::component)
                    .cloned();

                PaneLayout::builder()
                    .pane(*layout.pane())
                    .at(layout.at())
                    .size(layout.size())
                    .kind(kind)
                    .dir(dir)
                    .name(self.pane_name(window, layout.pane()))
                    .component(component)
                    .build()
            })
            .collect();
    }

    /// Return each of the windows of the session, and the panes of each, for a client which is
    /// listing them.
    pub fn window_summaries(&self) -> Vec<insh_api::WindowSummary> {
        return self
            .windows
            .iter()
            .map(|window| {
                let panes: Vec<insh_api::PaneSummary> = window
                    .tree()
                    .panes()
                    .into_iter()
                    .map(|pane| {
                        insh_api::PaneSummary::builder()
                            .pane(pane)
                            .name(self.pane_name(window, &pane))
                            .active(pane == window.active())
                            .build()
                    })
                    .collect();

                insh_api::WindowSummary::builder()
                    .window(window.id())
                    .name(window.name())
                    .panes(panes)
                    .active(window.id() == self.active)
                    .build()
            })
            .collect();
    }

    /// Return everything a client needs in order to know what to draw where.
    pub fn layout(&self) -> Layout {
        return Layout::builder()
            .session(self.id)
            .name(self.name.clone())
            .windows(
                self.windows
                    .iter()
                    .map(|window| {
                        WindowSummary::builder()
                            .window(window.id())
                            .name(window.name())
                            .build()
                    })
                    .collect(),
            )
            .window(self.window().id())
            .panes(self.layouts())
            .lines(match self.window().zoomed() {
                Some(_) => Vec::new(),
                None => self
                    .window()
                    .tree()
                    .lines(Location::default(), self.window_size()),
            })
            .pane(self.active_pane())
            .zoomed(self.window().zoomed().is_some())
            .synchronized(self.window().synchronized())
            .dir(self.starting_dir().cloned())
            .build();
    }

    /// Move the line on the far side of the pane the given number of rows or columns.
    pub fn drag(&mut self, panes: &[Uuid], split: Split, by: isize) -> bool {
        self.rescale();
        if !self.window_mut().tree_mut().drag(panes, split, by) {
            return false;
        }

        self.fit();
        return true;
    }

    /// Swap the pane with the one before or after it in the arrangement.
    pub fn swap(&mut self, pane: &Uuid, after: bool) -> bool {
        return self.window_mut().tree_mut().swap(pane, after);
    }

    /// Put each of two panes of the window being looked at where the other one was.
    pub fn swap_panes(&mut self, one: &Uuid, other: &Uuid) -> bool {
        let panes: Vec<Uuid> = self.window().tree().panes();
        if one == other || !panes.contains(one) || !panes.contains(other) {
            return false;
        }

        self.window_mut().tree_mut().exchange(one, other);
        return true;
    }

    /// Send what is typed to the pane, if it is one of the ones in the window being looked at.
    pub fn focus(&mut self, pane: Uuid) -> bool {
        let before: Uuid = self.window().active();
        if !self.window_mut().select(pane) {
            return false;
        }

        if before != pane {
            if let Some(before) = self.panes.get_mut(&before) {
                before.unfocus();
            }
        }
        return true;
    }

    /// Split the pane what is typed goes to, putting the new pane beside or below it.
    pub fn split(&mut self, pane: &Uuid, split: Split, new: Pane) -> bool {
        let id: Uuid = new.id();

        self.rescale();
        if !self.window_mut().tree_mut().split(pane, split, id) {
            return false;
        }

        self.add_pane(new);
        self.focus(id);
        self.fit();

        return true;
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Return a session with one window and one pane in it.
    fn session() -> Session {
        let mut session = Session::builder()
            .name("0")
            .windows(Vec::new())
            .active(Uuid::nil())
            .panes(HashMap::new())
            .size(Size::new(24, 80))
            .build();
        session.add_window(String::from("1"), Pane::empty(Size::new(23, 80)));

        return session;
    }

    #[test]
    fn test_swapping_two_panes_puts_each_where_the_other_was() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        let second: Pane = Pane::empty(Size::new(23, 40));
        let second_id: Uuid = second.id();
        session.split(&first, Split::Beside, second);
        let before: Vec<Uuid> = session.window().tree().panes();

        assert!(session.swap_panes(&first, &second_id));

        let after: Vec<Uuid> = session.window().tree().panes();
        assert_eq!(after, before.into_iter().rev().collect::<Vec<Uuid>>());
    }

    #[test]
    fn test_a_pane_is_not_swapped_with_itself_or_one_not_there() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();

        assert!(!session.swap_panes(&first, &first));
        assert!(!session.swap_panes(&first, &Uuid::from_u128(7)));
    }

    #[test]
    fn test_focusing_another_pane_takes_note_of_when_the_last_one_was_left() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        let second: Pane = Pane::empty(Size::new(23, 40));
        let second_id: Uuid = second.id();
        session.split(&first, Split::Beside, second);

        assert!(session.pane(&first).unwrap().unfocused().is_some());
        assert!(session.pane(&second_id).unwrap().unfocused().is_none());
    }

    #[test]
    fn test_no_starting_dir_until_one_is_set() {
        assert_eq!(session().starting_dir(), None);
        assert_eq!(session().layout().dir(), None);
    }

    #[test]
    fn test_a_window_goes_by_the_starting_dir_of_the_session_until_it_has_its_own() {
        let mut session: Session = session();

        session.set_dir(PathBuf::from("/session"));
        assert_eq!(
            session.layout().dir().map(PathBuf::as_path),
            Some(Path::new("/session"))
        );

        session.window_mut().set_dir(PathBuf::from("/window"));
        assert_eq!(
            session.layout().dir().map(PathBuf::as_path),
            Some(Path::new("/window"))
        );
    }

    #[test]
    fn test_a_starting_dir_set_for_a_window_is_not_the_one_of_a_new_window() {
        let mut session: Session = session();
        session.set_dir(PathBuf::from("/session"));
        session.window_mut().set_dir(PathBuf::from("/window"));

        session.add_window(String::from("2"), Pane::empty(Size::new(23, 80)));

        assert_eq!(
            session.starting_dir().map(PathBuf::as_path),
            Some(Path::new("/session"))
        );
    }

    #[test]
    fn test_a_pane_which_fills_the_window_goes_by_its_number_in_it() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        session.split(&first, Split::Beside, Pane::empty(Size::new(23, 80)));
        let second: Uuid = session.active_pane();

        session.window_mut().zoom(second);

        let names: Vec<String> = session
            .layouts()
            .iter()
            .map(|layout| layout.name().to_string())
            .collect();
        assert_eq!(names, vec![String::from("1")]);
    }

    #[test]
    fn test_a_pane_is_found_by_what_it_has_been_called() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        session.split(&first, Split::Beside, Pane::empty(Size::new(23, 80)));
        if let Some(pane) = session.pane_mut(&first) {
            pane.rename(String::from("logs"));
        }

        assert_eq!(
            session.find_pane(&Target::Named(String::from("logs"))),
            Some(first)
        );
        assert_eq!(
            session.find_pane(&Target::Named(String::from("1"))),
            Some(session.active_pane())
        );
    }

    #[test]
    fn test_what_is_typed_goes_to_the_pane_given_the_room_of_one_which_goes() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        session.split(&first, Split::Below, Pane::empty(Size::new(23, 80)));
        let bottom: Uuid = session.active_pane();
        session.split(&first, Split::Below, Pane::empty(Size::new(23, 80)));
        let middle: Uuid = session.active_pane();
        session.window_mut().select(bottom);
        session.remove_pane(&bottom);

        // The bottom one was split off of the middle one, which is given its room.
        assert_eq!(session.active_pane(), middle);
    }

    #[test]
    fn test_a_pane_called_a_number_goes_by_its_own_number() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        session.split(&first, Split::Beside, Pane::empty(Size::new(23, 80)));
        if let Some(pane) = session.pane_mut(&first) {
            pane.rename(String::from("1"));
        }

        // The first pane is not taken for the second, which is the one numbered one.
        assert_eq!(
            session.find_pane(&Target::Named(String::from("1"))),
            Some(session.active_pane())
        );
        assert_eq!(session.pane_name(session.window(), &first), "0");
    }

    #[test]
    fn test_removing_the_last_window_leaves_nothing_of_the_session() {
        let mut session: Session = session();
        let first: Uuid = session.active_pane();
        session.split(&first, Split::Below, Pane::empty(Size::new(23, 80)));
        let window: Uuid = session.window().id();

        assert!(!session.remove_window(&window));
    }

    /// Return how many columns each pane of the window being looked at has, from left to right.
    fn columns(session: &Session) -> Vec<usize> {
        let mut layouts: Vec<PaneLayout> = session.layouts();
        layouts.sort_by_key(|layout| layout.at().column);
        return layouts.iter().map(|layout| layout.size().columns).collect();
    }

    #[test]
    fn test_the_panes_keep_their_proportions_however_often_the_window_changes_size() {
        let mut session: Session = session();
        let pane: Uuid = session.active_pane();
        for _ in 0..2 {
            let new: Pane = Pane::empty(Size::new(23, 80));
            session.split(&pane, Split::Beside, new);
        }
        let before: Vec<usize> = columns(&session);

        for _ in 0..5 {
            session.resize(Size::new(24, 13));
            session.resize(Size::new(24, 251));
        }
        session.resize(Size::new(24, 80));

        assert_eq!(columns(&session), before);
    }
}
