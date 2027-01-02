//! Independent fingers on canvases and custom areas that opt in.

use winit::event::DeviceId;

use super::Context;
use crate::id::{Id, IdMap};
use crate::layout::Transform;

/// Identifies a finger from touch down to release or cancellation in one window.
///
/// A new touch gets a new id, even when the system reuses a finger slot.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let pad = ui.custom_area(0, 160, 160).multi_touch().response();
/// let first: Option<cpui::ContactId> = ui.contacts_on(&pad).active().next().map(|c| c.id);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContactId(u64);

/// One finger's position on a canvas or custom area.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let pad = ui.custom_area(0, 160, 160).multi_touch().response();
/// for contact in ui.contacts_on(&pad).active() {
///     let (x, y) = contact.position;
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Contact {
    /// Stable for the life of this touch.
    pub id: ContactId,
    /// Logical pixels from the area's top left. May be outside the area.
    pub position: (f32, f32),
    /// Logical pixels from the window's top left.
    pub window_position: (f32, f32),
}

/// What happened to a finger in a [touch event](Contacts::events).
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let pad = ui.custom_area(0, 160, 160).multi_touch().response();
/// for (phase, contact) in ui.contacts_on(&pad).events() {
///     if phase == cpui::TouchPhase::Down {
///         let start = contact.position;
///     }
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    /// The finger touched down in this area.
    Down,
    /// The finger moved, possibly outside the area.
    Move,
    /// The finger lifted.
    Up,
    /// The touch ended without a release. The position is the last known one.
    Cancel,
}

/// A borrowed view of the fingers that started in one multi-touch area.
///
/// Each finger stays with its area until it lifts, is cancelled or the area stops accepting
/// touches. These fingers do not also trigger pointer actions or pinches.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.canvas(160, 160).multi_touch().paint(|p| {
///     let touches = p.contacts();
///     let fingers = touches.active().count();
/// });
/// # });
/// ```
#[derive(Clone, Copy)]
pub struct Contacts<'a> {
    state: &'a ContactState,
    area: Option<(&'a Id, &'a Transform)>,
}

impl<'a> Contacts<'a> {
    fn local(self, point: Point) -> Option<Contact> {
        let (&owner, transform) = self.area?;
        (owner == point.owner).then(|| Contact {
            id: point.id,
            position: transform.inverse_point(point.at),
            window_position: point.at,
        })
    }

    /// Returns the fingers still down, including stationary ones, in touch-down order.
    ///
    /// Use this snapshot for continuous controls. An area that disappears, is disabled or
    /// falls behind a modal dialog loses its touches without seeing their final events.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let pad = ui.custom_area(0, 160, 160).multi_touch().response();
    /// let stick = ui.contacts_on(&pad).active().next().map_or((80.0, 80.0), |c| c.position);
    /// # });
    /// ```
    pub fn active(self) -> impl Iterator<Item = Contact> + 'a {
        self.state.active.iter().filter_map(move |&(_, point)| self.local(point))
    }

    /// Returns changes in arrival order, including touches that began and ended between frames.
    ///
    /// Reading does not consume events. They are available only in the first pass of the frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let pad = ui.custom_area(0, 160, 160).multi_touch().response();
    /// for (phase, finger) in ui.contacts_on(&pad).events() {
    ///     println!("{phase:?} at {:?}", finger.position);
    /// }
    /// # });
    /// ```
    pub fn events(self) -> impl Iterator<Item = (TouchPhase, Contact)> + 'a {
        self.state
            .events
            .iter()
            .filter_map(move |&(phase, point)| self.local(point).map(|contact| (phase, contact)))
    }
}

#[derive(Clone, Copy)]
struct Point {
    owner: Id,
    id: ContactId,
    at: (f32, f32),
}

// The native slot is unique only within a device and may be reused after a lift.
pub(crate) type Source = (DeviceId, u64);

#[derive(Default)]
pub(crate) struct ContactState {
    areas: IdMap<Id, Transform>,
    active: Vec<(Source, Point)>,
    events: Vec<(TouchPhase, Point)>,
    next: u64,
}

impl Context {
    fn contact_transform(&self, id: Id) -> Transform {
        let rect = self.full_rect_of(id).unwrap_or_default();
        Transform {
            x: rect.x,
            y: rect.y,
            scale: self.widget_transform(id).scale,
        }
    }

    pub(crate) fn register_contacts(&mut self, id: Id) {
        self.contacts.areas.insert(id, self.contact_transform(id));
    }

    pub(super) fn finish_contacts(&mut self) {
        // Do not replay events when the frame needs another pass.
        self.contacts.events.clear();
        if self.contacts.active.is_empty() {
            return;
        }
        let floor = self.modal_floor();
        for (_, point) in &self.contacts.active {
            let id = point.owner;
            let Some(&previous) = self.contacts.areas.get(&id) else {
                continue;
            };
            if floor > 0 && self.hits.iter().any(|&(hit, _, layer)| hit == id && layer < floor) {
                // A modal takes input away even from fingers already down behind it.
                self.contacts.areas.remove(&id);
                self.settle = true;
            } else {
                // A stationary finger changes local position when its area moves underneath it.
                self.relayout |= previous != self.contact_transform(id);
            }
        }
        self.contacts
            .active
            .retain(|(_, point)| self.contacts.areas.contains_key(&point.owner));
    }
}

impl ContactState {
    pub(crate) fn enabled(&self) -> bool {
        !self.areas.is_empty()
    }

    // Native events hit the last layout. Re-register areas as the next one is built.
    pub(super) fn begin_pass(&mut self) {
        self.areas.clear();
    }

    pub(super) fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    pub(crate) fn view(&self, id: Id) -> Contacts<'_> {
        let area = if self.active.is_empty() && self.events.is_empty() {
            None
        } else {
            self.areas.get_key_value(&id)
        };
        Contacts { state: self, area }
    }

    pub(super) fn cancel_all(&mut self) {
        self.events
            .extend(self.active.drain(..).map(|(_, point)| (TouchPhase::Cancel, point)));
    }

    pub(super) fn rescale(&mut self, ratio: f32) {
        let active = self.active.iter_mut().map(|(_, point)| point);
        for point in active.chain(self.events.iter_mut().map(|(_, point)| point)) {
            point.at = (point.at.0 * ratio, point.at.1 * ratio);
        }
    }

    pub(crate) fn start(&mut self, source: Source, target: Option<Id>, at: (f32, f32)) -> bool {
        if !self.enabled() {
            return false;
        }
        // A new down can be the first sign that the system dropped the previous release.
        self.update(source, TouchPhase::Cancel, at);
        let Some(owner) = target.filter(|id| self.areas.contains_key(id)) else {
            return false;
        };
        let point = Point {
            owner,
            id: ContactId(self.next),
            at,
        };
        self.next = self.next.wrapping_add(1);
        self.active.push((source, point));
        self.events.push((TouchPhase::Down, point));
        true
    }

    pub(crate) fn update(&mut self, source: Source, phase: TouchPhase, at: (f32, f32)) -> bool {
        let Some(index) = self.active.iter().position(|&(key, _)| key == source) else {
            return false;
        };
        let point = &mut self.active[index].1;
        // Android reports all fingers when any one moves, including stationary ones.
        if phase == TouchPhase::Move && point.at == at {
            return false;
        }
        // Cancellation need not come with a valid position. Keep the last known one.
        if phase != TouchPhase::Cancel {
            point.at = at;
        }
        self.events.push((phase, *point));
        if phase != TouchPhase::Move {
            self.active.remove(index);
        }
        true
    }
}
