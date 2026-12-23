//! Apply, the same for every page and both windows: each `Work` written and read back, one save with the last saved
//! one and only if all before it matched, and what becomes of the page afterwards.

use squire_core::edit::Edit;
use squire_core::session::WriteResult;
use squire_core::settings::Settings;

use super::{Page, Work};

/// The work in the order Apply writes it: the saved ones first (in the page's order), so the save covers all of them.
pub fn ordered(mut work: Vec<Work>) -> Vec<Work> {
    work.sort_by_key(|w| !w.saved); // stable
    work
}

/// Write `work` (from `ordered`) one by one with `write(edit, save)`; stop at the first failure: nothing more is
/// written, nothing saved.
pub fn run(work: &[Work], mut write: impl FnMut(&Edit, bool) -> WriteResult) -> Vec<WriteResult> {
    let last_saved = work.iter().rposition(|w| w.saved);
    let mut results = Vec::new();
    for (i, w) in work.iter().enumerate() {
        let result = write(&w.edit, Some(i) == last_saved);
        let ok = result.status == "ok";
        results.push(result);
        if !ok {
            break;
        }
    }
    results
}

/// Whether Apply of `work` (from `ordered`) on `device` would send an untested write the user has not accepted:
/// the window asks first (and calls `core::accept_untested`). Never in the demo.
pub fn needs_acceptance(device: &str, work: &[Work], demo: bool) -> bool {
    let last_saved = work.iter().rposition(|w| w.saved);
    !demo
        && work
            .iter()
            .enumerate()
            .any(|(i, w)| crate::core::sessions().needs_acceptance(device, w.edit.capability(), Some(i) == last_saved))
}

/// `run` against the device, or in the demo against nothing.
pub fn write_all(device: &str, work: &[Work], demo: bool) -> Vec<WriteResult> {
    run(work, |edit, save| {
        if demo {
            demo_result(save)
        } else {
            crate::core::write(device, edit, save)
        }
    })
}

/// What a write answers in `--demo`: nothing was sent.
fn demo_result(save: bool) -> WriteResult {
    WriteResult {
        status: "ok".into(),
        sent: Vec::new(),
        before: None,
        after: None,
        saved: save,
        message: "demo".into(),
        after_settings: None,
        feature: None,
    }
}

/// After `run`: what was written (and saved, where it has to be) becomes the value read, the rest stays pending.
/// `Ok`: the message of a complete Apply; `Err`: one line per change that did not go through.
pub fn finish(
    page: &mut Page,
    s: &mut Settings,
    work: &[Work],
    results: &[WriteResult],
) -> Result<String, Vec<String>> {
    // saved = every saved change written and matched, and the save (sent with the last of them) echoed
    let saved_count = work.iter().filter(|w| w.saved).count();
    let saved = results.iter().take(saved_count).filter(|r| r.status == "ok").count() == saved_count
        && (saved_count == 0 || results.get(saved_count - 1).is_some_and(|r| r.saved));
    let mut failed = Vec::new();
    for (w, r) in work.iter().zip(results) {
        if r.status == "ok" && (!w.saved || saved) {
            page.accept(s, w);
            continue;
        }
        let mut line = format!("{}: {}", page.change_title(&w.key), page.failure_text(r));
        if r.status == "ok" && !r.message.is_empty() {
            line += &format!(" ({})", r.message);
        }
        failed.push(line);
    }
    if failed.is_empty() && results.len() < work.len() {
        failed.push("Apply ended early, so not every change was written.".into());
    }
    if failed.is_empty() {
        Ok(page.success_title(work))
    } else {
        Err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{models, read};

    fn demo(kind: &str) -> (Page, Settings) {
        let model = models().into_iter().find(|m| m.kind == kind).unwrap();
        let s = read(true).settings[&model.id].clone();
        (Page::new(&model).unwrap(), s)
    }

    /// The keyboard page with sleep, a warning level and one painted key pending.
    fn keyboard_edited() -> (Page, Settings) {
        let (mut page, s) = demo("keyboard");
        if let (Page::Keyboard(p), Settings::Keyboard(k)) = (&mut page, &s) {
            p.start_per_key(k);
            p.pending.edit_sleep(k, Some(10));
            p.pending.edit_warning(k, 40);
        }
        (page, s)
    }

    fn result(status: &str, saved: bool) -> WriteResult {
        WriteResult {
            status: status.into(),
            saved,
            message: String::new(),
            ..demo_result(false)
        }
    }

    fn keys(work: &[Work]) -> Vec<&str> {
        work.iter().map(|w| w.key.as_str()).collect()
    }

    #[test]
    fn one_save_with_the_last_saved_change() {
        let (mut page, mut s) = keyboard_edited();
        let mut unordered = page.work(&s);
        unordered.reverse();
        let work = ordered(unordered);
        assert_eq!(keys(&work).last(), Some(&"kb_keys"));
        let mut saves = Vec::new();
        let results = run(&work, |_, save| {
            saves.push(save);
            result("ok", save)
        });
        assert_eq!(saves, [false, true, false]); // per-key colours are never saved
        assert_eq!(
            finish(&mut page, &mut s, &work, &results),
            Ok("Saved to the keyboard".into())
        );
        assert!(page.work(&s).is_empty());
        let Settings::Keyboard(k) = &s else { panic!() };
        assert_eq!((k.sleep_minutes, k.low_warning), (Some(10), Some(40)));
    }

    #[test]
    fn the_first_failure_stops_and_keeps_every_edit() {
        let (mut page, mut s) = keyboard_edited();
        let work = ordered(page.work(&s));
        let mut calls = 0;
        let results = run(&work, |_, _| {
            calls += 1;
            result(if calls == 2 { "asleep" } else { "ok" }, false)
        });
        assert_eq!(calls, 2);
        let lines = finish(&mut page, &mut s, &work, &results).unwrap_err();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("not saved"), "{}", lines[0]); // written, but the save never went out
        assert!(lines[1].contains("asleep"), "{}", lines[1]);
        assert_eq!(page.work(&s).len(), 3);
    }

    #[test]
    fn a_save_without_echo_is_no_success() {
        let (mut page, mut s) = demo("mouse");
        assert!(page.demo_edit(&s, "power", &[]));
        let work = ordered(page.work(&s));
        let lines = finish(&mut page, &mut s, &work, &[result("ok", false)]).unwrap_err();
        assert!(lines[0].contains("not saved"));
        assert_eq!(page.work(&s).len(), 1);
        // no result at all (the writing thread died) is not a success either
        assert!(finish(&mut page, &mut s, &work, &[]).is_err());
        assert_eq!(page.work(&s).len(), 1);
    }

    #[test]
    fn the_demo_sends_nothing_and_succeeds() {
        let (mut page, mut s) = demo("mouse");
        assert!(page.demo_edit(&s, "dpi", &[]));
        assert!(!page.demo_edit(&s, "dpi", &[])); // once
        let work = ordered(page.work(&s));
        let results = write_all("keris-ii-origin", &work, true);
        assert!(results.iter().all(|r| r.sent.is_empty()));
        assert_eq!(
            finish(&mut page, &mut s, &work, &results),
            Ok("Saved to the mouse".into())
        );
    }
}
