//! The buttons, fields and texts of another program's window, and pressing or
//! filling one of them (`control/uia.ps1`): Windows' UI Automation, which screen
//! readers use. An element is acted on only while it still has the name and the
//! kind it had when JARVIS looked.

use serde::Serialize;

use crate::Read;

/// The main parts of a window come before what is deep in its menus. Store
/// programs (Calculator) keep their buttons about five levels down.
pub const DEEPEST: u32 = 6;
pub const MOST: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    /// Windows' own name for it, for as long as it is there.
    #[serde(skip)]
    pub id: String,
    pub name: String,
    /// "Button", "Edit", "Text", …
    #[serde(rename = "type")]
    pub kind: String,
    pub automation_id: String,
    pub class_name: String,
    pub enabled: bool,
    pub focused: bool,
    pub password: bool,
    pub offscreen: bool,
    /// What it can do: "Invoke", "Value", …
    pub patterns: Vec<&'static str>,
    /// Never of a password field.
    pub value: String,
    pub depth: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inside {
    /// The window's handle.
    pub window: u64,
    pub title: String,
    pub program: String,
    pub elements: Vec<Element>,
    /// There are more than were read.
    pub more: bool,
    /// What could not be read.
    pub problems: Vec<String>,
}

/// An element as it was seen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub window: u64,
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Press,
    Fill(String),
    Focus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Did {
    /// "invoked", "toggled", …
    pub did: &'static str,
    /// It holds the text, or has the focus.
    pub holds: bool,
    pub window_open: bool,
}

/// A name as it is kept: on one line, and not longer than is compared later.
pub fn plain(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").chars().take(160).collect()
}

/// Of the window with this handle, or of the one in front.
///
/// # Errors
/// There is no such window, or it cannot be read.
pub fn inside(window: Option<u64>) -> Read<Inside> {
    here::inside(window)
}

/// # Errors
/// It is not there any more, it is another one, or it cannot do that.
pub fn act(known: &Known, act: &Act) -> Read<Did> {
    here::act(known, act)
}

#[cfg(not(windows))]
mod here {
    use super::{Act, Did, Inside, Known};
    use crate::{NotRead, Read};

    pub fn inside(_: Option<u64>) -> Read<Inside> {
        Err(NotRead::OnlyWindows)
    }
    pub fn act(_: &Known, _: &Act) -> Read<Did> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::collections::VecDeque;
    use std::thread::sleep;
    use std::time::Duration;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY};
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
    };
    use windows::Win32::UI::Accessibility::{
        AutomationElementMode_Full, CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2,
        IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
        IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
        IUIAutomationValuePattern, TreeScope_Children, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId,
        UIA_ControlTypePropertyId, UIA_ExpandCollapsePatternId, UIA_HasKeyboardFocusPropertyId, UIA_InvokePatternId,
        UIA_IsEnabledPropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId,
        UIA_IsInvokePatternAvailablePropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
        UIA_IsScrollPatternAvailablePropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
        UIA_IsTextPatternAvailablePropertyId, UIA_IsTogglePatternAvailablePropertyId,
        UIA_IsValuePatternAvailablePropertyId, UIA_NamePropertyId, UIA_NativeWindowHandlePropertyId, UIA_PROPERTY_ID,
        UIA_ProcessIdPropertyId, UIA_RuntimeIdPropertyId, UIA_SelectionItemPatternId, UIA_TogglePatternId,
        UIA_ValuePatternId, UIA_ValueValuePropertyId,
    };
    use windows::core::BSTR;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETTEXT, WM_GETTEXTLENGTH, WM_SETTEXT,
    };

    use super::{Act, DEEPEST, Did, Element, Inside, Known, MOST, plain};
    use crate::win::{Com, text, wide};
    use crate::{NotRead, Read, desk, holders};

    const ES_PASSWORD: i32 = 0x0020;
    const ES_READONLY: i32 = 0x0800;

    const CAN: [(UIA_PROPERTY_ID, &str); 7] = [
        (UIA_IsInvokePatternAvailablePropertyId, "Invoke"),
        (UIA_IsValuePatternAvailablePropertyId, "Value"),
        (UIA_IsTogglePatternAvailablePropertyId, "Toggle"),
        (UIA_IsSelectionItemPatternAvailablePropertyId, "SelectionItem"),
        (UIA_IsExpandCollapsePatternAvailablePropertyId, "ExpandCollapse"),
        (UIA_IsTextPatternAvailablePropertyId, "Text"),
        (UIA_IsScrollPatternAvailablePropertyId, "Scroll"),
    ];

    /// The kinds from number 50000 on.
    const KINDS: [&str; 41] = [
        "Button",
        "Calendar",
        "CheckBox",
        "ComboBox",
        "Edit",
        "Hyperlink",
        "Image",
        "ListItem",
        "List",
        "Menu",
        "MenuBar",
        "MenuItem",
        "ProgressBar",
        "RadioButton",
        "ScrollBar",
        "Slider",
        "Spinner",
        "StatusBar",
        "Tab",
        "TabItem",
        "Text",
        "ToolBar",
        "ToolTip",
        "Tree",
        "TreeItem",
        "Custom",
        "Group",
        "Thumb",
        "DataGrid",
        "DataItem",
        "Document",
        "SplitButton",
        "Window",
        "Pane",
        "Header",
        "HeaderItem",
        "Table",
        "TitleBar",
        "Separator",
        "SemanticZoom",
        "AppBar",
    ];

    fn said(what: &str) -> impl Fn(windows::core::Error) -> NotRead + '_ {
        move |e| NotRead::Refused(format!("{what}: {}", e.message()))
    }

    fn no(why: &str) -> NotRead {
        NotRead::Refused(why.to_owned())
    }

    /// The list of numbers in one of Windows' arrays, which ends here.
    ///
    /// # Safety
    /// `list` is null, or an array of whole numbers that nobody else gives back.
    unsafe fn numbers(list: *mut SAFEARRAY) -> windows::core::Result<Vec<i32>> {
        if list.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: the numbers are read while the array is held, and it ends once.
        unsafe {
            let read = || {
                let n = SafeArrayGetUBound(list, 1)? - SafeArrayGetLBound(list, 1)? + 1;
                let mut at = std::ptr::null_mut();
                SafeArrayAccessData(list, &raw mut at)?;
                let n = usize::try_from(n).unwrap_or(0);
                let all = std::slice::from_raw_parts(at.cast::<i32>(), n).to_vec();
                SafeArrayUnaccessData(list)?;
                Ok(all)
            };
            let all = read();
            let _ = SafeArrayDestroy(list);
            all
        }
    }

    struct Eyes {
        uia: IUIAutomation,
        /// Everything that is asked of an element, told in one answer: each
        /// question goes to the other program, and that is slow.
        all: IUIAutomationCacheRequest,
        _com: Com,
    }

    impl Eyes {
        fn open() -> Read<Self> {
            let com = Com::here();
            let work = || {
                // SAFETY: Windows counts who uses each object.
                unsafe {
                    let newer = CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER);
                    let uia: IUIAutomation = match newer {
                        Ok(newer) => {
                            // A program that hangs does not hold JARVIS up for as long as Windows would let it.
                            let _ = newer.SetConnectionTimeout(5_000);
                            let _ = newer.SetTransactionTimeout(10_000);
                            newer.into()
                        }
                        Err(_) => CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?,
                    };
                    let all = uia.CreateCacheRequest()?;
                    all.SetAutomationElementMode(AutomationElementMode_Full)?;
                    let usual = [
                        UIA_RuntimeIdPropertyId,
                        UIA_NamePropertyId,
                        UIA_ControlTypePropertyId,
                        UIA_AutomationIdPropertyId,
                        UIA_ClassNamePropertyId,
                        UIA_IsEnabledPropertyId,
                        UIA_HasKeyboardFocusPropertyId,
                        UIA_IsPasswordPropertyId,
                        UIA_IsOffscreenPropertyId,
                        UIA_ProcessIdPropertyId,
                        UIA_NativeWindowHandlePropertyId,
                        UIA_ValueValuePropertyId,
                    ];
                    for one in usual.into_iter().chain(CAN.map(|(can, _)| can)) {
                        all.AddProperty(one)?;
                    }
                    Ok((uia, all))
                }
            };
            let (uia, all) = work().map_err(said("UI Automation did not start"))?;
            Ok(Self { uia, all, _com: com })
        }

        fn window(&self, handle: u64) -> Read<IUIAutomationElement> {
            let handle = HWND(handle as *mut _);
            // SAFETY: a window that is gone is refused.
            unsafe { self.uia.ElementFromHandleBuildCache(handle, &self.all) }.map_err(said("the window is gone"))
        }

        fn id(&self, one: &IUIAutomationElement) -> String {
            // SAFETY: the array is given back once, in `numbers`.
            let numbers = unsafe { one.GetRuntimeId().and_then(|list| numbers(list)) };
            let numbers: Vec<String> = numbers.unwrap_or_default().iter().map(i32::to_string).collect();
            numbers.join(".")
        }

        fn kind(one: &IUIAutomationElement) -> String {
            // SAFETY: it was asked for with the element.
            let kind = unsafe { one.CachedControlType() }.map_or(0, |kind| kind.0);
            let n = usize::try_from(kind - 50_000).unwrap_or(usize::MAX);
            KINDS.get(n).copied().unwrap_or("Custom").to_owned()
        }

        fn look(&self, one: &IUIAutomationElement, depth: u32) -> windows::core::Result<Element> {
            // SAFETY: everything that is read was asked for with the element.
            unsafe {
                let yes = |property| {
                    let told = one.GetCachedPropertyValue(property);
                    told.is_ok_and(|told| bool::try_from(&told).unwrap_or(false))
                };
                let password = one.CachedIsPassword()?.as_bool();
                let patterns: Vec<&str> = CAN.iter().filter(|(can, _)| yes(*can)).map(|(_, name)| *name).collect();
                let value = if !password && patterns.contains(&"Value") {
                    let told = one.GetCachedPropertyValue(UIA_ValueValuePropertyId);
                    let told = told
                        .ok()
                        .and_then(|told| BSTR::try_from(&told).ok())
                        .unwrap_or_default();
                    told.to_string().chars().take(200).collect()
                } else {
                    String::new()
                };
                let short = |text: windows::core::Result<BSTR>, most: usize| -> String {
                    text.unwrap_or_default().to_string().chars().take(most).collect()
                };
                Ok(Element {
                    id: self.id(one),
                    name: plain(&one.CachedName()?.to_string()),
                    kind: Self::kind(one),
                    automation_id: short(one.CachedAutomationId(), 80),
                    class_name: short(one.CachedClassName(), 80),
                    enabled: one.CachedIsEnabled()?.as_bool(),
                    focused: one.CachedHasKeyboardFocus()?.as_bool(),
                    password,
                    offscreen: one.CachedIsOffscreen()?.as_bool(),
                    patterns,
                    value,
                    depth,
                })
            }
        }

        fn children(&self, one: &IUIAutomationElement, most: i32) -> windows::core::Result<Vec<IUIAutomationElement>> {
            // SAFETY: only as many are taken as there are.
            unsafe {
                let shown = self.uia.ControlViewCondition()?;
                let all = one.FindAllBuildCache(TreeScope_Children, &shown, &self.all)?;
                (0..all.Length()?.min(most)).map(|n| all.GetElement(n)).collect()
            }
        }

        /// The element JARVIS looked at, and not another one in its place.
        fn find(&self, root: IUIAutomationElement, known: &Known) -> Read<IUIAutomationElement> {
            let mut next = VecDeque::from([(root, 0)]);
            let mut seen = 0;
            while let Some((one, depth)) = next.pop_front() {
                seen += 1;
                if self.id(&one) == known.id {
                    let kind = Self::kind(&one);
                    if kind != known.kind {
                        return Err(NotRead::Refused(format!(
                            "It changed since JARVIS looked: it is now a {kind}."
                        )));
                    }
                    // SAFETY: it was asked for with the element.
                    let name = unsafe { one.CachedName() }.unwrap_or_default().to_string();
                    if plain(&name) != known.name {
                        return Err(no("It changed since JARVIS looked: its name is different now."));
                    }
                    return Ok(one);
                }
                if depth < DEEPEST && seen < 4 * MOST {
                    let inner = self.children(&one, 100).unwrap_or_default();
                    next.extend(inner.into_iter().map(|child| (child, depth + 1)));
                }
            }
            Err(no("The element is no longer there."))
        }
    }

    pub fn inside(window: Option<u64>) -> Read<Inside> {
        let handle = match window {
            Some(window) => window,
            None => match desk::in_front()? {
                Some(front) => front.handle,
                None => return Err(no("There is no window in front.")),
            },
        };
        let eyes = Eyes::open()?;
        let root = eyes.window(handle)?;
        // SAFETY: both were asked for with the element.
        let (title, process) = unsafe {
            let title = root.CachedName().unwrap_or_default().to_string();
            (title, root.CachedProcessId().unwrap_or(0).cast_unsigned())
        };
        let program = holders::programs()?.remove(&process).unwrap_or_default();
        let mut all = Inside {
            window: handle,
            title: title.chars().take(160).collect(),
            program,
            ..Inside::default()
        };
        let mut next = VecDeque::from([(root, 0)]);
        let mut trouble = |why: String| {
            if all.problems.len() < 20 {
                all.problems.push(why);
            }
        };
        while let Some((one, depth)) = next.pop_front() {
            if all.elements.len() >= MOST {
                all.more = true;
                break;
            }
            match eyes.look(&one, depth) {
                Ok(element) => all.elements.push(element),
                Err(e) => {
                    trouble(format!(
                        "an element at depth {depth} could not be read: {}",
                        e.message()
                    ));
                    continue;
                }
            }
            if depth < DEEPEST {
                match eyes.children(&one, 100) {
                    Ok(children) => next.extend(children.into_iter().map(|child| (child, depth + 1))),
                    Err(e) => {
                        let kind = Eyes::kind(&one);
                        let why = e.message();
                        trouble(format!(
                            "the children of the {kind} at depth {depth} could not be read: {why}"
                        ));
                    }
                }
            }
        }
        Ok(all)
    }

    /// What Windows says to a message for a text field, within three seconds.
    ///
    /// # Safety
    /// `more` fits the message.
    unsafe fn tell(field: *mut std::ffi::c_void, message: u32, size: usize, more: isize) -> Read<usize> {
        let mut said = 0;
        // SAFETY: as the caller says; a program that hangs is not waited for.
        let taken = unsafe { SendMessageTimeoutW(field, message, size, more, SMTO_ABORTIFHUNG, 3_000, &raw mut said) };
        if taken == 0 {
            return Err(no("the program did not answer"));
        }
        Ok(said)
    }

    /// A text field with many lines is often a window of its own that takes its text in a message.
    fn fill_old(one: &IUIAutomationElement, words: &str) -> Read<bool> {
        // SAFETY: both were asked for with the element.
        let (field, class) = unsafe {
            let class = one.CachedClassName().unwrap_or_default().to_string();
            (one.CachedNativeWindowHandle().unwrap_or_default().0, class)
        };
        let is_field = class == "Edit" || class.starts_with("RichEdit");
        if field.is_null() || !is_field {
            return Err(no("The element does not take a value."));
        }
        // SAFETY: the texts end with a zero, and the place has the length that is told.
        unsafe {
            let style = GetWindowLongW(field, GWL_STYLE);
            if style & ES_PASSWORD != 0 {
                return Err(no("JARVIS does not type into password fields."));
            }
            if style & ES_READONLY != 0 {
                return Err(no("The element is read-only."));
            }
            let new = wide(words);
            if tell(field, WM_SETTEXT, 0, new.as_ptr() as isize)? == 0 {
                return Err(no("The text box did not take the text."));
            }
            sleep(Duration::from_millis(150));
            let long = tell(field, WM_GETTEXTLENGTH, 0, 0)? + 1;
            let mut now = vec![0_u16; long];
            tell(field, WM_GETTEXT, long, now.as_mut_ptr() as isize)?;
            Ok(text(&now) == words)
        }
    }

    pub fn act(known: &Known, act: &Act) -> Read<Did> {
        let eyes = Eyes::open()?;
        let root = eyes.window(known.window)?;
        let one = eyes.find(root, known)?;
        let refused = said("the program did not do it");
        let mut did = Did {
            window_open: true,
            ..Did::default()
        };
        // SAFETY: Windows counts who uses each object, and a pattern that is not there is refused.
        unsafe {
            match act {
                Act::Press => {
                    if !one.CurrentIsEnabled().map_err(&refused)?.as_bool() {
                        return Err(no("The element is disabled."));
                    }
                    // Windows says of a tick box that it can be invoked too. Ticking it is what is meant.
                    let ticks = known.kind == "CheckBox";
                    let toggle = || one.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId);
                    did.did = if let Some(it) = ticks.then(toggle).and_then(Result::ok) {
                        it.Toggle().map_err(&refused)?;
                        "toggled"
                    } else if let Ok(it) = one.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                        it.Invoke().map_err(&refused)?;
                        "invoked"
                    } else if let Ok(it) = toggle() {
                        it.Toggle().map_err(&refused)?;
                        "toggled"
                    } else if let Ok(it) =
                        one.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                    {
                        it.Select().map_err(&refused)?;
                        "selected"
                    } else if let Ok(it) =
                        one.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                    {
                        it.Expand().map_err(&refused)?;
                        "expanded"
                    } else {
                        return Err(no(
                            "The element cannot be pressed: it has no invoke, toggle, select or expand pattern.",
                        ));
                    };
                    did.holds = true;
                    sleep(Duration::from_millis(300));
                    did.window_open = desk::state(known.window)?.exists;
                }
                Act::Fill(words) => {
                    if one.CurrentIsPassword().map_err(&refused)?.as_bool() {
                        return Err(no("JARVIS does not type into password fields."));
                    }
                    did.did = "set_value";
                    did.holds = match one.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                        Ok(it) => {
                            if it.CurrentIsReadOnly().map_err(&refused)?.as_bool() {
                                return Err(no("The element is read-only."));
                            }
                            it.SetValue(&BSTR::from(words.as_str())).map_err(&refused)?;
                            sleep(Duration::from_millis(150));
                            it.CurrentValue().map_err(&refused)? == words.as_str()
                        }
                        // A field with many lines breaks them its own way.
                        Err(_) => fill_old(&one, &words.replace("\r\n", "\n").replace('\n', "\r\n"))?,
                    };
                }
                Act::Focus => {
                    did.did = "focus";
                    one.SetFocus().map_err(&refused)?;
                    sleep(Duration::from_millis(150));
                    did.holds = one.CurrentHasKeyboardFocus().map_err(&refused)?.as_bool();
                }
            }
        }
        Ok(did)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_is_kept_on_one_line() {
        assert_eq!(super::plain("  Save \r\n as…\t"), "Save as…");
        assert_eq!(super::plain(&"é ".repeat(200)).chars().count(), 160);
    }
}
