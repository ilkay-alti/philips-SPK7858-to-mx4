use std::io;
use std::mem::size_of;
use std::process::{Command, Stdio};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

use crate::core::actions::{Action, MouseClickAction, SystemAction};
use crate::platform::windows::keymap::{
    combo_to_win_chord, media_to_win, system_action_to_win_chord, WinKeySpec,
};
use crate::platform::{InputInjector, PlatformError};

const OPEN_MOUSE_EXTRA_INFO: usize = 0x4F4D_5345;

fn make_key_input(spec: WinKeySpec, key_up: bool) -> INPUT {
    let mut flags = 0;
    if spec.extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }

    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: spec.vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OPEN_MOUSE_EXTRA_INFO,
            },
        },
    }
}

fn build_chord_inputs(chord: &[WinKeySpec]) -> Vec<INPUT> {
    if chord.is_empty() {
        return Vec::new();
    }

    let (modifiers, trigger) = chord.split_at(chord.len() - 1);
    let trigger_spec = trigger[0];
    let mut inputs = Vec::with_capacity(chord.len() * 2);

    for &m in modifiers {
        inputs.push(make_key_input(m, false));
    }
    inputs.push(make_key_input(trigger_spec, false));
    inputs.push(make_key_input(trigger_spec, true));
    for &m in modifiers.iter().rev() {
        inputs.push(make_key_input(m, true));
    }

    inputs
}

#[derive(Default)]
pub struct WindowsInputInjector;

impl WindowsInputInjector {
    fn send_chord(&self, chord: &[WinKeySpec]) -> Result<(), PlatformError> {
        let inputs = build_chord_inputs(chord);
        if inputs.is_empty() {
            return Ok(());
        }

        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent == 0 {
            let err = io::Error::last_os_error();
            return Err(PlatformError::Backend(format!(
                "SendInput failed (UIPI may block injection into elevated windows): {err}"
            )));
        }
        Ok(())
    }

    fn send_mouse_click(&self, click: MouseClickAction) -> Result<(), PlatformError> {
        let (down_flag, up_flag) = match click {
            MouseClickAction::LeftClick => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseClickAction::RightClick => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseClickAction::MiddleClick => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        let inputs = [
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: down_flag,
                        time: 0,
                        dwExtraInfo: OPEN_MOUSE_EXTRA_INFO,
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: up_flag,
                        time: 0,
                        dwExtraInfo: OPEN_MOUSE_EXTRA_INFO,
                    },
                },
            },
        ];

        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent == 0 {
            let err = io::Error::last_os_error();
            return Err(PlatformError::Backend(format!(
                "SendInput(mouse) failed: {err}"
            )));
        }
        Ok(())
    }

    fn spawn_terminal(&self) -> Result<(), PlatformError> {
        for binary in ["wt.exe", "pwsh.exe", "powershell.exe", "cmd.exe"] {
            match Command::new(binary)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_) => {
                    tracing::info!(terminal = %binary, "launched Windows terminal");
                    return Ok(());
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => {
                    tracing::warn!(terminal = %binary, %err, "failed to launch terminal candidate");
                }
            }
        }

        Err(PlatformError::Backend(
            "could not launch Windows Terminal, PowerShell, or cmd.exe".to_string(),
        ))
    }
}

impl InputInjector for WindowsInputInjector {
    fn execute(&self, action: &Action) -> Result<(), PlatformError> {
        match action {
            Action::None | Action::TriggerActionsRing => Ok(()),
            Action::KeyCombo(combo) => {
                let chord = combo_to_win_chord(combo);
                self.send_chord(&chord)
            }
            Action::Media(media) => self.send_chord(&[media_to_win(*media)]),
            Action::MouseClick(click) => self.send_mouse_click(*click),
            Action::System(SystemAction::LaunchTerminal) => self.spawn_terminal(),
            Action::System(sys) => {
                if let Some(chord) = system_action_to_win_chord(*sys) {
                    self.send_chord(&chord)
                } else {
                    Ok(())
                }
            }
        }
    }

    fn inject_wheel(&self, delta_x: i32, delta_y: i32) -> Result<(), PlatformError> {
        let mut inputs = Vec::with_capacity(2);
        let step = WHEEL_DELTA as i32;
        if delta_y != 0 {
            inputs.push(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: delta_y.saturating_mul(step) as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dwExtraInfo: OPEN_MOUSE_EXTRA_INFO,
                    },
                },
            });
        }
        if delta_x != 0 {
            inputs.push(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: delta_x.saturating_mul(step) as u32,
                        dwFlags: MOUSEEVENTF_HWHEEL,
                        time: 0,
                        dwExtraInfo: OPEN_MOUSE_EXTRA_INFO,
                    },
                },
            });
        }
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent == 0 {
            let err = io::Error::last_os_error();
            return Err(PlatformError::Backend(format!(
                "SendInput(wheel) failed: {err}"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_LEFT, VK_LWIN};

    #[test]
    fn builds_ordered_win32_sendinput_chord_with_extended_and_keyup_flags() {
        assert!(build_chord_inputs(&[]).is_empty());

        let chord = [
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::standard(VK_LCONTROL),
            WinKeySpec::extended(VK_LEFT),
        ];
        let inputs = build_chord_inputs(&chord);
        assert_eq!(inputs.len(), 6);

        unsafe {
            // Press Win (extended), Ctrl (standard), Left (extended)
            assert_eq!(inputs[0].r#type, INPUT_KEYBOARD);
            assert_eq!(inputs[0].Anonymous.ki.wVk, VK_LWIN);
            assert_eq!(inputs[0].Anonymous.ki.dwFlags, KEYEVENTF_EXTENDEDKEY);
            assert_eq!(inputs[0].Anonymous.ki.dwExtraInfo, OPEN_MOUSE_EXTRA_INFO);

            assert_eq!(inputs[1].Anonymous.ki.wVk, VK_LCONTROL);
            assert_eq!(inputs[1].Anonymous.ki.dwFlags, 0);

            assert_eq!(inputs[2].Anonymous.ki.wVk, VK_LEFT);
            assert_eq!(inputs[2].Anonymous.ki.dwFlags, KEYEVENTF_EXTENDEDKEY);

            // Release Left, Ctrl, Win in exact reverse order
            assert_eq!(inputs[3].Anonymous.ki.wVk, VK_LEFT);
            assert_eq!(
                inputs[3].Anonymous.ki.dwFlags,
                KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            );

            assert_eq!(inputs[4].Anonymous.ki.wVk, VK_LCONTROL);
            assert_eq!(inputs[4].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);

            assert_eq!(inputs[5].Anonymous.ki.wVk, VK_LWIN);
            assert_eq!(
                inputs[5].Anonymous.ki.dwFlags,
                KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            );
        }
    }
}
