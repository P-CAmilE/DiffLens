use cpui::{Input, Key as K, KeyCode, Shortcut};
use difflens_ui::{
    geom::Point,
    input::{Event, Key, Modifiers, MouseButton as Button},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct InputState {
    pointer: Option<Point>,
    click: Option<(Instant, Point, Button, u8)>,
    focus: Option<bool>,
    dragging: bool,
    shift: bool,
    preedit: (String, Option<usize>),
}
fn named(k: K) -> Option<Key> {
    Some(match k {
        K::Enter => Key::Enter,
        K::Escape => Key::Escape,
        K::Backspace => Key::Backspace,
        K::Tab => Key::Tab,
        K::Delete => Key::Delete,
        K::Insert => Key::Insert,
        K::Space => Key::Space,
        K::Left | K::WordLeft => Key::Left,
        K::Right | K::WordRight => Key::Right,
        K::Up => Key::Up,
        K::Down => Key::Down,
        K::Home => Key::Home,
        K::End => Key::End,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::F1 => Key::F(1),
        K::F2 => Key::F(2),
        K::F3 => Key::F(3),
        K::F4 => Key::F(4),
        K::F5 => Key::F(5),
        K::F6 => Key::F(6),
        K::F7 => Key::F(7),
        K::F8 => Key::F(8),
        K::F9 => Key::F(9),
        K::F10 => Key::F(10),
        K::F11 => Key::F(11),
        K::F12 => Key::F(12),
        _ => return None,
    })
}

#[cfg(target_os = "macos")]
fn option_held() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // Read only the Option flag of the combined session for Option-click.
    unsafe { CGEventSourceFlagsState(0) & (1 << 19) != 0 }
}
#[cfg(not(target_os = "macos"))]
fn option_held() -> bool {
    false
}

pub fn held(input: &Input) -> Modifiers {
    Modifiers {
        ctrl: input.command,
        mac_control: false,
        shift: input.shift,
        alt: option_held(),
    }
}
impl InputState {
    pub fn events(
        &mut self,
        input: &Input,
        focused: bool,
        origin: f32,
        terminal: bool,
    ) -> Vec<Event> {
        let mut out = Vec::new();
        if self.focus.replace(focused) != Some(focused) {
            out.push(Event::FocusChanged(focused))
        }
        let pointer = input.pointer.map(|(x, y)| Point::new(x, y - origin));
        let pos = pointer.or(self.pointer).unwrap_or(Point::new(-1., -1.));
        let mods = held(input);
        if input.shift && !self.shift {
            out.push(Event::Key {
                key: Key::Shift,
                mods,
                repeat: false,
            })
        }
        self.shift = input.shift;
        if pointer != self.pointer {
            out.push(pointer.map(Event::MouseMove).unwrap_or(Event::MouseLeave));
            self.pointer = pointer;
        }
        if self.dragging != input.file_hover || input.file_hover {
            self.dragging = input.file_hover;
            out.push(Event::FilesHover(input.file_hover.then_some(pos)));
        }
        if !input.dropped.is_empty() {
            out.push(Event::Files(input.dropped.clone()))
        }
        for (button, down, up) in [
            (
                Button::Left,
                input.pressed,
                input.released || input.drag_ended.is_some(),
            ),
            (Button::Middle, input.middle_pressed, input.middle_released),
            (Button::Right, input.secondary, input.secondary),
            (Button::Back, input.back, input.back),
            (Button::Forward, input.forward, input.forward),
        ] {
            if down {
                let now = Instant::now();
                let clicks = match self.click {
                    Some((at, p, b, n))
                        if b == button
                            && now.duration_since(at) < Duration::from_millis(480)
                            && (pos.x - p.x).abs() < 5.
                            && (pos.y - p.y).abs() < 5. =>
                    {
                        n % 3 + 1
                    }
                    _ => 1,
                };
                self.click = Some((now, pos, button, clicks));
                out.push(Event::MouseDown {
                    pos,
                    button,
                    clicks,
                    mods,
                })
            }
            if up {
                out.push(Event::MouseUp { pos, button, mods })
            }
        }
        if input.cancel {
            out.push(Event::MouseUp {
                pos: Point::new(-1., -1.),
                button: Button::Left,
                mods,
            })
        }
        if input.scroll != 0. || input.scroll_x != 0. {
            out.push(Event::Wheel {
                pos,
                delta: Point::new(input.scroll_x, input.scroll),
                mods,
            })
        }
        let caret = input.preedit_cursor.map(|(_, b)| b);
        if self.preedit.0 != input.preedit || self.preedit.1 != caret {
            self.preedit = (input.preedit.clone(), caret);
            out.push(Event::Preedit {
                text: input.preedit.clone(),
                caret,
            });
        }
        let mut pasted = false;
        for &Shortcut { key, mods: m } in &input.shortcuts {
            let mods = Modifiers {
                ctrl: m.cmd || (!cfg!(target_os = "macos") && m.ctrl),
                mac_control: cfg!(target_os = "macos") && m.ctrl,
                alt: m.alt,
                shift: m.shift,
            };
            let key = match key {
                KeyCode::Named(k) => match named(k) {
                    Some(k) => k,
                    None => continue,
                },
                // Some macOS input sources report full-width punctuation even with
                // Command held. Normalize the shortcut only, leaving typed text intact.
                #[cfg(target_os = "macos")]
                KeyCode::Char(c @ '！'..='～') if m.cmd => {
                    let ascii = b'!' + (c as u32 - '！' as u32) as u8;
                    Key::Char(char::from(ascii).to_ascii_lowercase())
                }
                KeyCode::Char(c) => Key::Char(c.to_ascii_lowercase()),
            };
            if cfg!(target_os = "macos") && terminal && m.ctrl && !m.cmd && key != Key::Tab {
                // A PTY expects the xterm Control bit, never a Command shortcut.
                out.push(Event::TerminalKey {
                    key,
                    mods: Modifiers {
                        ctrl: true,
                        mac_control: false,
                        ..mods
                    },
                });
                continue;
            }
            pasted |= (key == Key::Char('v') && mods.ctrl && !mods.alt)
                || (key == Key::Insert && mods.shift);
            out.push(Event::Key {
                key,
                mods,
                repeat: false,
            });
        }
        if input.shortcuts.is_empty() {
            for k in input.keys.iter().copied().filter_map(named) {
                out.push(Event::Key {
                    key: k,
                    mods,
                    repeat: false,
                })
            }
        }
        // Paste is handled by the focused editor (including clipboard images and URLs).
        if !pasted && !input.text.is_empty() {
            out.push(Event::Text(input.text.clone()))
        }
        out
    }
}
