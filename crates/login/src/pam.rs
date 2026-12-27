// SPDX-FileCopyrightText: 2013 Martin Bříza <mbriza@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! PAM decides who may log in, and prepares the session. This is the only place that calls its library.
use anyhow::{Result, bail};
use libc::{c_char, c_int, c_void};
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::ptr;
use zeroize::Zeroizing;

/// What PAM says while it decides
pub enum Line<'a> {
    /// Nobody may see the answer to this.
    Secret(&'a str),
    Question(&'a str),
    Delay(u32),
    Info(&'a str),
    Trouble(&'a str),
}

/// Gives the answer, if there is one. Nothing means that we give up.
type Talk<'a> = Box<dyn FnMut(Line) -> Option<Zeroizing<String>> + 'a>;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    /// Always 0
    code: c_int,
}

#[repr(C)]
struct Conversation {
    talk: unsafe extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

#[repr(C)]
struct Handle([u8; 0]);

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(service: *const c_char, user: *const c_char, talk: *const Conversation, handle: *mut *mut Handle) -> c_int;
    fn pam_end(handle: *mut Handle, status: c_int) -> c_int;
    fn pam_authenticate(handle: *mut Handle, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut Handle, flags: c_int) -> c_int;
    fn pam_setcred(handle: *mut Handle, flags: c_int) -> c_int;
    fn pam_open_session(handle: *mut Handle, flags: c_int) -> c_int;
    fn pam_close_session(handle: *mut Handle, flags: c_int) -> c_int;
    fn pam_set_item(handle: *mut Handle, item: c_int, value: *const c_void) -> c_int;
    fn pam_get_item(handle: *const Handle, item: c_int, value: *mut *const c_void) -> c_int;
    fn pam_putenv(handle: *mut Handle, line: *const c_char) -> c_int;
    fn pam_getenvlist(handle: *mut Handle) -> *mut *mut c_char;
    fn pam_strerror(handle: *mut Handle, error: c_int) -> *const c_char;
}

const SUCCESS: c_int = 0;
const OUT_OF_MEMORY: c_int = 5;
const NEW_PASSWORD: c_int = 12;
const NO_ANSWER: c_int = 19;
const USER: c_int = 2;
const TERMINAL: c_int = 3;
const ESTABLISH: c_int = 2;
const DELETE: c_int = 4;
const SECRET: c_int = 1;
const QUESTION: c_int = 2;
const TROUBLE: c_int = 3;
const INFO: c_int = 4;
/// PAM_MAX_NUM_MSG
const MOST: usize = 32;

/// PAM calls this while one of its functions runs.
unsafe extern "C" fn talk(count: c_int, lines: *mut *const Message, answers: *mut *mut Response, data: *mut c_void) -> c_int {
    if lines.is_null() || answers.is_null() || data.is_null() {
        return NO_ANSWER;
    }
    let Some(count) = usize::try_from(count).ok().filter(|c| (1..=MOST).contains(c)) else { return NO_ANSWER };
    // Safety: `data` is what `Pam::start` gave, and nobody else uses it while PAM runs.
    let talk = unsafe { &mut *data.cast::<Talk>() };
    let mut given = Vec::with_capacity(count);
    for i in 0..count {
        // Safety: Linux's PAM gives an array of `count` pointers to messages with a text that ends in 0.
        let (style, text) = unsafe {
            let Some(line) = (*lines.add(i)).as_ref() else { return NO_ANSWER };
            (line.style, if line.text.is_null() { c"" } else { CStr::from_ptr(line.text) }.to_string_lossy())
        };
        let (line, is_question) = match style {
            SECRET => (Line::Secret(&text), true),
            QUESTION => (Line::Question(&text), true),
            TROUBLE => (Line::Trouble(&text), false),
            INFO => (Line::Info(&text), false),
            // Kinds nobody can show. KDE's skips them too, and a module that sends one as an extra goes on.
            _ => { given.push(None); continue }
        };
        let answer = talk(line);
        if is_question && answer.as_ref().is_none_or(|a| a.contains('\0')) {
            return NO_ANSWER;
        }
        given.push(answer);
    }
    // Safety: PAM frees all of it with C's `free`.
    unsafe {
        let all = libc::calloc(count, size_of::<Response>()).cast::<Response>();
        if all.is_null() {
            return OUT_OF_MEMORY;
        }
        for (i, answer) in given.iter().enumerate() {
            // Information and errors have no response, unlike an empty password.
            let Some(answer) = answer else { continue };
            let text = libc::calloc(answer.len() + 1, 1).cast::<u8>();
            if text.is_null() {
                (0..i).for_each(|i| libc::free((*all.add(i)).text.cast()));
                libc::free(all.cast());
                return OUT_OF_MEMORY;
            }
            ptr::copy_nonoverlapping(answer.as_bytes().as_ptr(), text, answer.len());
            (*all.add(i)).text = text.cast();
        }
        *answers = all;
    }
    SUCCESS
}

/// Installing a callback replaces PAM's sleep. The worker must still wait the whole time.
unsafe extern "C" fn delay(result: c_int, micros: u32, data: *mut c_void) {
    if result != SUCCESS {
        // Safety: the same conversation as in talk.
        (unsafe { &mut *data.cast::<Talk>() })(Line::Delay(micros));
        std::thread::sleep(std::time::Duration::from_micros(micros.into()));
    }
}

/// One login, from the password to the end of the session
pub struct Pam<'a> {
    handle: *mut Handle,
    /// PAM has a pointer to this.
    _talk: Box<Talk<'a>>,
    last: c_int,
    has_credentials: bool,
    is_open: bool,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Fine,
    /// Right, but too old
    Expired,
    Wrong(String),
}

impl<'a> Pam<'a> {
    pub fn start(service: &str, user: &str, talk_with: impl FnMut(Line) -> Option<Zeroizing<String>> + 'a) -> Result<Self> {
        let (service, user) = (CString::new(service)?, CString::new(user)?);
        let mut ours: Box<Talk<'a>> = Box::new(Box::new(talk_with));
        let conversation = Conversation { talk, data: ptr::from_mut(&mut *ours).cast() };
        let mut handle = ptr::null_mut();
        // Safety: PAM copies the texts and `conversation`. What that points to lives in a box, as long as the handle.
        let result = unsafe { pam_start(service.as_ptr(), user.as_ptr(), &conversation, &mut handle) };
        if result != SUCCESS || handle.is_null() {
            bail!("PAM doesn't start: error {result}");
        }
        Ok(Self { handle, _talk: ours, last: SUCCESS, has_credentials: false, is_open: false })
    }

    fn error(&self, code: c_int) -> String {
        // Safety: it always returns a text that stays.
        unsafe { CStr::from_ptr(pam_strerror(self.handle, code)) }.to_string_lossy().into_owned()
    }

    fn check(&mut self, what: &str, result: c_int) -> Result<()> {
        self.last = result;
        if result != SUCCESS {
            bail!("PAM can't {what}: {}", self.error(result));
        }
        Ok(())
    }

    /// For an existing session. No account or password expiry check, no new session.
    pub fn unlock(&mut self) -> Result<()> {
        const FAIL_DELAY: c_int = 10;
        const REFRESH: c_int = 16;
        // Safety: the callback lives as long as the program. PAM supplies our conversation data.
        unsafe {
            pam_set_item(self.handle, FAIL_DELAY, delay as *const c_void);
            let result = pam_authenticate(self.handle, 0);
            self.check("authenticate", result)?;
            // The old credentials are still valid if the refresh fails.
            pam_setcred(self.handle, REFRESH);
        }
        Ok(())
    }

    pub fn unavailable(&self) -> bool {
        matches!(self.last, 9 | 28) // PAM_AUTHINFO_UNAVAIL or PAM_MODULE_UNKNOWN
    }

    pub fn no_information(&self) -> bool { self.last == 9 }

    /// Whether this is the user, and whether they may log in now
    pub fn verdict(&mut self) -> Verdict {
        // Safety: here and below, the handle is valid until we are dropped.
        self.last = unsafe { pam_authenticate(self.handle, 0) };
        if self.last == SUCCESS {
            self.last = unsafe { pam_acct_mgmt(self.handle, 0) };
        }
        match self.last {
            SUCCESS => Verdict::Fine,
            NEW_PASSWORD => Verdict::Expired,
            other => Verdict::Wrong(self.error(other)),
        }
    }

    /// PAM can give the user another name than somebody has typed.
    pub fn user(&mut self) -> Result<String> {
        let mut name = ptr::null();
        let result = unsafe { pam_get_item(self.handle, USER, &mut name) };
        self.check("say who it is", result)?;
        if name.is_null() {
            bail!("PAM doesn't know who it is");
        }
        // Safety: this one is a text that ends in 0.
        Ok(unsafe { CStr::from_ptr(name.cast()) }.to_str()?.into())
    }

    /// Groups and the like. They have to be there before the session.
    pub fn prepare(&mut self) -> Result<()> {
        let result = unsafe { pam_setcred(self.handle, ESTABLISH) };
        self.has_credentials = result == SUCCESS;
        self.check("give the user their rights", result)
    }

    pub fn set_terminal(&mut self, file: &str) -> Result<()> {
        let file = CString::new(file)?;
        let result = unsafe { pam_set_item(self.handle, TERMINAL, file.as_ptr().cast()) };
        self.check("take the terminal", result)
    }

    pub fn open(&mut self, variables: &BTreeMap<String, String>) -> Result<()> {
        for (name, value) in variables {
            let line = CString::new(format!("{name}={value}"))?;
            let result = unsafe { pam_putenv(self.handle, line.as_ptr()) };
            self.check("take a variable", result)?;
        }
        let result = unsafe { pam_open_session(self.handle, 0) };
        self.is_open = result == SUCCESS;
        self.check("open the session", result)
    }

    /// With those from its settings and from systemd
    pub fn variables(&self) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        // Safety: a list of texts that ends with a null pointer. All of it is ours to free.
        unsafe {
            let list = pam_getenvlist(self.handle);
            let mut next = list;
            while !next.is_null() && !(*next).is_null() {
                if let Some((name, value)) = CStr::from_ptr(*next).to_string_lossy().split_once('=') {
                    all.insert(name.to_owned(), value.to_owned());
                }
                libc::free((*next).cast());
                next = next.add(1);
            }
            libc::free(list.cast());
        }
        all
    }
}

impl Drop for Pam<'_> {
    fn drop(&mut self) {
        // Safety: the handle isn't used after this.
        unsafe {
            if self.is_open {
                self.last = pam_close_session(self.handle, 0);
            }
            if self.has_credentials {
                pam_setcred(self.handle, DELETE);
            }
            pam_end(self.handle, self.last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation() {
        let mut reply: Talk = Box::new(|line| matches!(line, Line::Secret(_)).then(|| String::new().into()));
        let lines = [INFO, TROUBLE, SECRET].map(|style| Message { style, text: c"".as_ptr() });
        let mut messages = lines.each_ref().map(ptr::from_ref);
        let mut answers = ptr::null_mut();
        // Safety: same layout and ownership as Linux PAM.
        unsafe {
            assert_eq!(talk(3, messages.as_mut_ptr(), &mut answers, ptr::from_mut(&mut reply).cast()), SUCCESS);
            let empty = [0, 1, 2].map(|i| {
                let text = (*answers.add(i)).text;
                libc::free(text.cast());
                text.is_null()
            });
            libc::free(answers.cast());
            assert_eq!(empty, [true, true, false]);
        }
    }
}
