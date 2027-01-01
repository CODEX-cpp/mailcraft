// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An agent's question is answered by hand only once that very question has been on the screen for
//! a while: by a click that began after that, by a screen reader or with Space, on any of its
//! buttons.

use std::sync::mpsc::Receiver;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, ViewportId};
use egui_kittest::kittest::{NodeT, Queryable};
use mailcraft_engine::Session;
use serde_json::{Value, json};

use crate::people_view::testing::{self, Window};

/// Frames (1/60 s each) well short of the wait, and well past it.
const SOON: usize = 20;
const LATER: usize = 45;

/// The window with a message being written to people outside, so that all three buttons are there.
fn window() -> Window {
    let mut s = Session::empty();
    s.run("account.add", &json!({"email": "avery@lumen.example", "displayName": "Avery Quinn"})).unwrap();
    let mut h = testing::window_on(s.mailbox.clone(), "view.mail");
    let to = "a.one@brightfield.example; b.two@brightfield.example; c.three@brightfield.example; d.four@corvid.example; e.five@corvid.example";
    h.state_mut().execute("mail.new", json!({"to": to, "subject": "Plans"})).unwrap();
    h.run_steps(3);
    h
}

/// An agent asks to send the message.
fn ask(h: &mut Window) -> Receiver<Value> {
    let (req, rx) = crate::control::ControlRequest::new("engine.execute", json!({"command": "compose.send"}));
    let before = h.state().asking.len();
    let _ = crate::control::handle(h.state_mut(), &egui::Context::default(), &req.from_agent(vec![]));
    assert_eq!(h.state().asking.len(), before + 1);
    rx
}

fn at(h: &Window, button: &str) -> Pos2 {
    h.state().hit.rect(button, 0).unwrap().center()
}

fn button(h: &mut Window, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.step();
}

/// A click at once, with none of the waiting of `testing::click`.
fn click(h: &mut Window, pos: Pos2) {
    button(h, pos, true);
    button(h, pos, false);
}

fn main_window(h: &mut Window, change: impl FnOnce(&mut egui::ViewportInfo)) {
    change(h.input_mut().viewports.entry(ViewportId::ROOT).or_default());
}

#[test]
fn no_button_answers_a_question_that_just_came_up() {
    for name in ["agentYes", "agentNo", "agentBcc"] {
        let mut h = window();
        let rx = ask(&mut h);
        h.run_steps(2);
        let pos = at(&h, name);
        click(&mut h, pos);
        h.run_steps(SOON);
        click(&mut h, pos);
        assert!(h.state().asking.len() == 1 && rx.try_recv().is_err(), "{name}: nobody can have read it yet");
        h.run_steps(LATER);
        click(&mut h, pos);
        assert!(h.state().asking.is_empty() && rx.try_recv().is_ok(), "{name}: read, and answered");
    }
}

#[test]
fn a_double_click_answers_one_question_and_the_next_has_its_own_wait() {
    let mut h = window();
    let (first, second) = (ask(&mut h), ask(&mut h));
    h.run_steps(LATER);
    let pos = at(&h, "agentNo");
    click(&mut h, pos);
    click(&mut h, pos);
    assert!(first.try_recv().is_ok());
    assert!(h.state().asking.len() == 1 && second.try_recv().is_err(), "the second click was for the first question");
    h.run_steps(SOON);
    click(&mut h, pos);
    assert!(second.try_recv().is_err(), "the time the second waited behind the first doesn't count");
    h.run_steps(LATER);
    click(&mut h, pos);
    assert!(h.state().asking.is_empty() && second.try_recv().is_ok());
}

#[test]
fn a_press_from_before_the_wait_was_over_answers_nothing_when_it_is_let_go() {
    // Held from the question's first moments.
    let mut h = window();
    let rx = ask(&mut h);
    h.run_steps(2);
    let pos = at(&h, "agentYes");
    button(&mut h, pos, true);
    h.run_steps(LATER - 5);
    button(&mut h, pos, false);
    assert!(h.state().asking.len() == 1 && rx.try_recv().is_err());
    // Pressed on the question before, in the very frame this one took its place. (A third waits, so
    // that the button stays where it was.)
    let (next, _third) = (ask(&mut h), ask(&mut h));
    h.run_steps(LATER);
    let pos = at(&h, "agentNo");
    click(&mut h, pos);
    assert!(rx.try_recv().is_ok());
    button(&mut h, pos, true);
    assert_eq!(at(&h, "agentNo"), pos);
    h.run_steps(LATER - 5);
    button(&mut h, pos, false);
    assert!(h.state().asking.len() == 2 && next.try_recv().is_err());
    // A click that began now answers it.
    click(&mut h, pos);
    assert!(next.try_recv().is_ok());
}

#[test]
fn the_wait_starts_again_when_the_window_was_out_of_sight() {
    type Change = fn(&mut Window, bool);
    let ways: [(&str, Change); 4] = [
        ("minimized", |h, away| main_window(h, |v| v.minimized = Some(away))),
        ("covered", |h, away| main_window(h, |v| v.occluded = Some(away))),
        ("hidden", |h, away| h.state_mut().window_hidden = away),
        ("not in front", |h, away| h.input_mut().focused = !away),
    ];
    for (how, change) in ways {
        for read_before in [false, true] {
            let mut h = window();
            if !read_before {
                change(&mut h, true);
            }
            let rx = ask(&mut h);
            h.run_steps(LATER);
            change(&mut h, true);
            h.run_steps(LATER);
            let pos = at(&h, "agentYes");
            change(&mut h, false);
            click(&mut h, pos);
            h.run_steps(SOON);
            click(&mut h, pos);
            assert!(h.state().asking.len() == 1 && rx.try_recv().is_err(), "{how}, read before: {read_before}");
            h.run_steps(LATER);
            click(&mut h, pos);
            assert!(rx.try_recv().is_ok(), "{how}, read before: {read_before}");
        }
    }
}

/// The system doesn't always say that a window can't be seen: it may just draw no frames.
#[test]
fn the_wait_starts_again_when_no_frame_was_drawn_for_a_while() {
    for frames_before in [2, LATER] {
        let mut h = window();
        let rx = ask(&mut h);
        h.run_steps(frames_before);
        let pos = at(&h, "agentYes");
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + 20.0);
        h.step();
        h.input_mut().time = None;
        click(&mut h, pos);
        h.run_steps(SOON);
        click(&mut h, pos);
        assert!(h.state().asking.len() == 1 && rx.try_recv().is_err(), "{frames_before} frames before");
        h.run_steps(LATER);
        click(&mut h, pos);
        assert!(rx.try_recv().is_ok(), "{frames_before} frames before");
    }
}

#[test]
fn a_screen_reader_and_space_wait_too() {
    let mut h = window();
    let rx = ask(&mut h);
    h.run_steps(2);
    for name in [tl!("Send Anyway"), tl!("Move to Bcc"), tl!("Don't Send")] {
        h.get_by_role_and_label(Role::Button, name).click_accesskit();
        h.run_steps(2);
        h.get_by_role_and_label(Role::Button, name).focus();
        h.run_steps(2);
        testing::key(&mut h, Key::Space);
        assert!(h.state().asking.len() == 1 && rx.try_recv().is_err(), "{name}");
    }
    h.run_steps(LATER);
    assert!(!h.get_by_role_and_label(Role::Button, tl!("Don't Send")).accesskit_node().is_disabled());
    h.get_by_role_and_label(Role::Button, tl!("Don't Send")).click_accesskit();
    h.run_steps(2);
    assert!(h.state().asking.is_empty() && rx.try_recv().is_ok_and(|v| v["ok"] == false));
}

/// Out of sight, the window's logic runs and no frame of it: a short while of that counts too.
#[test]
fn the_wait_starts_again_when_only_the_logic_ran() {
    let mut h = window();
    let rx = ask(&mut h);
    h.run_steps(LATER);
    let pos = at(&h, "agentYes");
    let ctx = h.ctx.clone();
    h.state_mut().window_hidden = true;
    h.state_mut().logic(&ctx);
    h.state_mut().window_hidden = false;
    click(&mut h, pos);
    click(&mut h, pos);
    assert!(h.state().asking.len() == 1 && rx.try_recv().is_err());
    h.run_steps(LATER);
    click(&mut h, pos);
    assert!(rx.try_recv().is_ok());
}
