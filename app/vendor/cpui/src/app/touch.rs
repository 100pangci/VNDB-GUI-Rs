//! Independent touch areas and the gestures for touches that start elsewhere.

use std::time::Duration;

use crate::TouchPhase;
use crate::context::Context;
use crate::context::contacts::Source;
use crate::id::Id;
use crate::input::{Input, TOUCH_SLOP};
use crate::platform::Instant;

/// A press held this long is a secondary press, and its release is not a click.
const LONG_PRESS: Duration = Duration::from_millis(500);

/// How long a finger rests without moving before the widget under it looks pressed, and how long
/// a widget looks pressed after a tap. The press itself arrives when the finger lifts as a tap.
const TAP_TIME: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
struct Finger {
    id: Source,
    start: (f32, f32),
    target: Option<Id>,
    last: (f32, f32),
    since: Instant,
    dragging: bool,
    /// On a widget that handles drags: press arrives on touch down, with no scrolling or long
    /// press.
    grabbed: bool,
    /// Long press fired.
    held: bool,
    /// Touch down stopped an active fling: lifting without dragging is not a tap.
    caught: bool,
    /// A second finger came down: the two pinch, and it no longer taps, scrolls or presses.
    pinched: bool,
}

impl Finger {
    fn past_slop(&self, (x, y): (f32, f32)) -> bool {
        (x - self.start.0).hypot(y - self.start.1) > TOUCH_SLOP
    }
}

/// The first two uncaptured fingers are tracked: one taps, scrolls and presses, two pinch.
#[derive(Debug, Default)]
pub(super) struct Touch {
    finger: Option<Finger>,
    /// The second finger, while it pinches with the first, and where it is.
    second: Option<(Source, (f32, f32))>,
    /// Until when a tapped widget looks pressed.
    tapped: Option<Instant>,
}

impl Touch {
    /// Routes a finger without letting an independent contact change the shared pointer.
    /// Returns whether the input changed.
    pub(super) fn handle(
        &mut self,
        ctx: &mut Context,
        id: Source,
        phase: TouchPhase,
        at: (f32, f32),
        now: Instant,
    ) -> bool {
        let first = self.finger.as_ref().filter(|f| f.id == id);
        let second = self.second.filter(|&(other, _)| other == id);
        let last = first.map(|f| f.last).or_else(|| second.map(|(_, at)| at));
        if phase == TouchPhase::Down {
            if last.is_some() {
                return false;
            }
            // Only independent areas need a hit test for the second and later fingers.
            let target = if self.finger.is_none() || ctx.contacts.enabled() {
                ctx.pointer_hit(at).0
            } else {
                None
            };
            if ctx.contacts.start(id, target, at) {
                return true;
            }
            if let Some(finger) = &mut self.finger {
                if finger.pinched {
                    return false;
                }
                finger.pinched = true;
                self.second = Some((id, at));
                ctx.cancel_touch_scroll();
                ctx.input.cancel = true;
            } else {
                self.start(id, target, at, now, ctx);
            }
        } else if last.is_none() {
            // Only a down can choose a target. This also ignores pen hover and late releases.
            return ctx.contacts.update(id, phase, at);
        } else if phase == TouchPhase::Move {
            // Android reports all fingers when any one moves, including stationary ones.
            if last == Some(at) {
                return false;
            }
            self.moved(first.is_some(), at, &mut ctx.input);
        } else if first.is_some() {
            self.end(at, phase == TouchPhase::Cancel, now, ctx);
        } else {
            self.second = None;
        }
        ctx.input.touch = true;
        true
    }

    fn start(
        &mut self,
        id: Source,
        target: Option<Id>,
        at: (f32, f32),
        now: Instant,
        ctx: &mut Context,
    ) {
        if self.tapped.take().is_some() {
            ctx.touched = None;
        }
        ctx.input.pointer = Some(at);
        let grabbed = target.is_some_and(|id| ctx.grabbers.contains(&id));
        let caught = ctx.catch_fling();
        let input = &mut ctx.input;
        input.down = true;
        // Drag-grabbing widgets (sliders, scrollbar thumbs, selection handles) receive the press
        // on touch down; other widgets receive it on lift once a tap is distinguished from a
        // scroll drag or long press, so scrolling from an input never focuses it.
        if grabbed {
            input.pressed = true;
        }
        self.finger = Some(Finger {
            id,
            start: at,
            target,
            last: at,
            since: now,
            dragging: false,
            grabbed,
            held: false,
            caught,
            pinched: false,
        });
    }

    /// Beyond [`TOUCH_SLOP`] the press is cancelled and movement scrolls.
    fn moved(&mut self, first: bool, at: (f32, f32), input: &mut Input) {
        let Some(finger) = self.finger.as_mut() else {
            return;
        };
        if finger.pinched {
            // The two fingers zoom by how much further apart they are, about their middle.
            let Some((_, other)) = self.second.as_mut() else {
                return;
            };
            let apart = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1);
            let before = apart(finger.last, *other);
            if first {
                finger.last = at;
            } else {
                *other = at;
            }
            let (c, d) = (finger.last, *other);
            let center = ((c.0 + d.0) / 2.0, (c.1 + d.1) / 2.0);
            if before > 0.0 {
                input.pinch_by(apart(c, d) / before, center);
            }
            input.pointer = Some(center);
            return;
        }
        let past_slop = finger.past_slop(at);
        if !finger.dragging && !finger.grabbed && !finger.held && past_slop {
            finger.dragging = true;
            input.cancel = true;
        }
        // A grabbed widget dragged past the slop is no longer a caught tap: its lift is not
        // cancelled.
        if finger.grabbed && past_slop {
            finger.caught = false;
        }
        if finger.dragging {
            input.scroll_x += finger.last.0 - at.0;
            input.scroll += finger.last.1 - at.1;
            input.touch_scroll = true;
        }
        finger.last = at;
        input.pointer = Some(at);
    }

    /// Handles lift or cancellation of the primary finger.
    fn end(&mut self, at: (f32, f32), cancelled: bool, now: Instant, ctx: &mut Context) {
        let Some(finger) = self.finger.take() else {
            return;
        };
        self.second = None;
        if cancelled {
            ctx.cancel_touch_scroll();
        }
        // A tap is delivered on lift, but cannot move its press to a different control.
        let missed = !finger.grabbed
            && !finger.held
            && (finger.past_slop(at) || ctx.pointer_hit(at).0 != finger.target);
        let cancel = cancelled || finger.dragging || finger.caught || finger.pinched || missed;
        if !(cancel || finger.grabbed || finger.held) {
            (ctx.input.pressed, ctx.touched) = (true, finger.target);
            self.tapped = Some(now + TAP_TIME);
        }
        let input = &mut ctx.input;
        // A long press cancelled its press already; lifting from it drops what it dragged.
        input.cancel |= cancel;
        (input.pointer, input.released, input.down) = (Some(at), true, false);
    }

    /// Shows a resting finger's widget pressed, fires a long press, and ends the pressed look of
    /// a tap, when due. Returns whether to draw a frame, and when to check again, if at all.
    pub(super) fn poll(&mut self, now: Instant, ctx: &mut Context) -> (bool, Option<Instant>) {
        let (mut changed, mut next) = (false, None);
        let mut at = |time: Instant| next = Some(next.map_or(time, |t: Instant| t.min(time)));
        if let Some(until) = self.tapped {
            if now < until {
                at(until);
            } else {
                (self.tapped, ctx.touched, changed) = (None, None, true);
            }
        }
        let Some(finger) = self.finger.as_mut() else {
            return (changed, next);
        };
        if finger.dragging || finger.grabbed || finger.held || finger.caught || finger.pinched {
            return (changed, next);
        }
        let rested = finger.since + TAP_TIME;
        if now < rested {
            at(rested);
            return (changed, next);
        }
        let on_target = ctx.pointer_hit(finger.last).0 == finger.target;
        let pressed = finger.target.filter(|_| on_target);
        changed |= ctx.touched != pressed;
        ctx.touched = pressed;
        let due = finger.since + LONG_PRESS;
        if now < due {
            at(due);
        } else if on_target {
            finger.held = true;
            (ctx.input.secondary, ctx.input.cancel, changed) = (true, true, true);
        }
        (changed, next)
    }
}

#[cfg(test)]
mod tests;
