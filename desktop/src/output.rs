use anyhow::{Context, Result};
use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::thread::sleep;
use std::time::Duration;

/// Put `text` into whatever window currently has keyboard focus.
/// `mode = "paste"`: put the text on the clipboard and send Ctrl+V (reliable for Persian/Arabic/RTL and long text).
/// `mode = "type"`: simulate Unicode key strokes (no clipboard use, but slower and layout-dependent on X11).
pub fn insert_text(text: &str, mode: &str, restore_clipboard: bool) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    match mode {
        "type" => type_text(text),
        _ => paste_text(text, restore_clipboard),
    }
}

fn paste_text(text: &str, restore_clipboard: bool) -> Result<()> {
    let mut clip = Clipboard::new().context("cannot access the system clipboard")?;
    let previous = if restore_clipboard {
        clip.get_text().ok()
    } else {
        None
    };
    clip.set_text(text.to_owned())
        .context("cannot write the transcription to the clipboard")?;
    // Give the clipboard owner (us) a moment to settle before the target app asks for the data.
    sleep(Duration::from_millis(80));

    let mut enigo = Enigo::new(&Settings::default())
        .context("cannot connect to the display server to send Ctrl+V")?;
    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };
    #[cfg(target_os = "windows")]
    let v = Key::Other(0x56); // VK_V
    #[cfg(not(target_os = "windows"))]
    let v = Key::Unicode('v');
    enigo
        .key(modifier, Direction::Press)
        .and_then(|_| enigo.key(v, Direction::Click))
        .and_then(|_| enigo.key(modifier, Direction::Release))
        .context("cannot send Ctrl+V to the focused window")?;

    if let Some(prev) = previous {
        // Wait until the target app has read the clipboard, then put the user's old clipboard back.
        // Only restore if nothing else copied in the meantime.
        sleep(Duration::from_millis(700));
        let unchanged = clip
            .get_text()
            .map(|cur| cur == text)
            .unwrap_or(false);
        if unchanged {
            let _ = clip.set_text(prev);
        }
    }
    Ok(())
}

fn type_text(text: &str) -> Result<()> {
    let mut enigo = Enigo::new(&Settings::default())
        .context("cannot connect to the display server to type text")?;
    enigo.text(text).context("cannot type text into the focused window")?;
    Ok(())
}
