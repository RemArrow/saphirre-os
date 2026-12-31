// SPDX-FileCopyrightText: 2018-2020 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! What others can call, in short: one line for each interface, method, signal and property. Methods have what goes in, and
//! what comes out.
use std::collections::BTreeSet;
use std::fmt::Write;

pub const NOTICES: &str = "/org/freedesktop/Notifications";
pub const SERVER: &str = "/JobViewServer";
pub const JOBS: &str = "/org/kde/notificationmanager/jobs";
pub const OWN: &str = "/org/saphirre/Notices";

const EVERYWHERE: &str = "
interface org.freedesktop.DBus.Properties
method Get interface_name:s property_name:s > value:v
method Set interface_name:s property_name:s value:v >
method GetAll interface_name:s > values:a{sv}
signal PropertiesChanged interface_name:s changed_properties:a{sv} invalidated_properties:as
interface org.freedesktop.DBus.Introspectable
method Introspect > xml_data:s
interface org.freedesktop.DBus.Peer
method Ping >
method GetMachineId > machine_uuid:s";

const ABOUT_NOTICES: &str = "
interface org.freedesktop.Notifications
signal NotificationClosed id:u reason:u
signal ActionInvoked id:u action_key:s
signal NotificationReplied id:u text:s
signal ActivationToken id:u activation_token:s
method Notify app_name:s replaces_id:u app_icon:s summary:s body:s actions:as hints:a{sv} timeout:i > id:u
method CloseNotification id:u >
method GetCapabilities > caps:as
method GetServerInformation > name:s vendor:s version:s spec_version:s
method Inhibit desktop_entry:s reason:s hints:a{sv} > cookie:u
method UnInhibit cookie:u >
property Inhibited b
interface org.kde.NotificationManager
method RegisterWatcher >
method UnRegisterWatcher >
method InvokeAction id:u action_key:s >";

const ABOUT_SERVER: &str = "
interface org.kde.kuiserver
method registerService service:s objectPath:s >
method emitJobUrlsChanged >
method requiresJobTracker > is_required:b
method registeredJobContacts > contacts:as
signal jobUrlsChanged urls:as
signal requiresJobTrackerChanged is_required:b
interface org.kde.JobViewServer
method requestView appName:s appIconName:s capabilities:i > trackerPath:o
interface org.kde.JobViewServerV2
method requestView desktopEntry:s capabilities:i hints:a{sv} > trackerPath:o";

const ABOUT_JOB: &str = "
interface org.kde.JobViewV2
method terminate errorMessage:s >
method setSuspended suspended:b >
method setTotalAmount amount:t unit:s >
method setProcessedAmount amount:t unit:s >
method setPercent percent:u >
method setSpeed bytesPerSecond:t >
method setInfoMessage message:s >
method setDescriptionField number:u name:s value:s > res:b
method clearDescriptionField number:u >
method setDestUrl destUrl:v >
method setError errorCode:u >
signal suspendRequested
signal resumeRequested
signal cancelRequested
interface org.kde.JobViewV3
method terminate errorCode:u errorMessage:s hints:a{sv} >
method update properties:a{sv} >
signal updateRequested
signal suspendRequested
signal resumeRequested
signal cancelRequested";

const ABOUT_OWN: &str = "
interface org.saphirre.Notices1
method List > notices:aa{sv}
method Jobs > jobs:aa{sv}
method Expire id:u >
method Dismiss id:u >
method Invoke id:u action:s activation_token:s >
method Reply id:u text:s >
method Suspend job:u >
method Resume job:u >
method Cancel job:u >";

/// What the object at this path has. Nothing if there is none.
fn about(path: &str, jobs: &[&str]) -> &'static str {
    match path {
        NOTICES => ABOUT_NOTICES,
        SERVER => ABOUT_SERVER,
        OWN => ABOUT_OWN,
        _ if jobs.contains(&path) => ABOUT_JOB,
        _ => "",
    }
}

/// Whether a path has an interface, and this one a method
pub fn has(path: &str, interface: &str, method: Option<&str>, jobs: &[&str]) -> bool {
    let mut is_inside = false;
    [about(path, jobs), EVERYWHERE].iter().flat_map(|a| a.lines()).any(|line| match line.split_once(' ') {
        Some(("interface", name)) => {
            is_inside = interface.is_empty() || name == interface;
            is_inside && method.is_none()
        }
        Some(("method", rest)) => is_inside && method.is_some_and(|m| rest.split(' ').next() == Some(m)),
        _ => false,
    })
}

/// Whether there is an object at this path, or below it
pub fn is_there(path: &str, jobs: &[&str]) -> bool { !about(path, jobs).is_empty() || !below(path, jobs).is_empty() }

fn below<'a>(path: &str, jobs: &[&'a str]) -> BTreeSet<&'a str> {
    let before = if path == "/" { "/".into() } else { format!("{path}/") };
    [NOTICES, SERVER, OWN].iter().chain(jobs).filter_map(|p| p.strip_prefix(&*before)?.split('/').next()).collect()
}

/// The description of an object that D-Bus wants
pub fn describe(path: &str, jobs: &[&str]) -> String {
    let mut out = String::from("<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\"\n\"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node>\n");
    let mut is_open = false;
    let all = about(path, jobs).lines().chain(if is_there(path, jobs) { EVERYWHERE } else { "" }.lines());
    for line in all.filter(|l| !l.is_empty()) {
        let mut words = line.split(' ');
        let (kind, name) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        if kind == "interface" {
            let _ = writeln!(out, "{}  <interface name=\"{name}\">", if is_open { "  </interface>\n" } else { "" });
            is_open = true;
            continue;
        }
        if kind == "property" {
            let _ = writeln!(out, "    <property name=\"{name}\" type=\"{}\" access=\"read\"/>", words.next().unwrap_or_default());
            continue;
        }
        let _ = writeln!(out, "    <{kind} name=\"{name}\">");
        let mut way = if kind == "method" { " direction=\"in\"" } else { "" };
        for word in words {
            if let Some((name, kind)) = word.split_once(':') {
                let _ = writeln!(out, "      <arg name=\"{name}\" type=\"{kind}\"{way}/>");
            } else {
                way = " direction=\"out\"";
            }
        }
        let _ = writeln!(out, "    </{kind}>");
    }
    if is_open {
        out.push_str("  </interface>\n");
    }
    for name in below(path, jobs) {
        let _ = writeln!(out, "  <node name=\"{name}\"/>");
    }
    out + "</node>\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_has_what() {
        let job = format!("{JOBS}/JobView_7");
        let jobs = [&*job];
        assert!(has(NOTICES, "org.freedesktop.Notifications", Some("Notify"), &jobs) && has(NOTICES, "", Some("InvokeAction"), &jobs) && has(&job, "org.kde.JobViewV3", None, &jobs));
        assert!(!has(NOTICES, "org.freedesktop.Notifications", Some("InvokeAction"), &jobs) && !has(SERVER, "org.kde.JobViewV3", None, &jobs) && !has(&job, "", Some("NotificationClosed"), &jobs));
        assert!(is_there("/", &[]) && is_there("/org/freedesktop", &[]) && !is_there("/org/free", &[]) && !is_there(&job, &[]) && is_there(JOBS, &jobs) && !is_there(JOBS, &[]));
        let text = describe(NOTICES, &[]);
        assert_eq!((text.matches("<interface").count(), text.matches("</interface>").count()), (5, 5));
        assert!(text.contains("<arg name=\"id\" type=\"u\" direction=\"out\"/>") && describe("/org", &jobs).contains("<node name=\"kde\"/>"));
    }
}
