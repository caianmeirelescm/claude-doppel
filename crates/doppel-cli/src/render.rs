//! Human-readable output: aligned tables and the doctor report. Pure functions that return text, so they can
//! be tested without a terminal.

use crate::ops::doctor::{Check, CheckStatus, DoctorReport};
use crate::ops::list::ListReport;
use crate::ops::restore::KeptEntry;
use crate::ops::settings::SettingsView;
use crate::ops::signing::SigningView;
use doppel_core::LocalSigningStatus;

/// Lays out `rows` under `headers` with every column as wide as its widest cell (counted in characters).
#[must_use]
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let columns = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(columns) {
            widths[i] = widths[i].max(cell.chars().count());
        }
    }
    let line = |cells: Vec<&str>| {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i + 1 == columns {
                out.push_str(cell);
            } else {
                out.push_str(cell);
                let pad = widths[i].saturating_sub(cell.chars().count());
                out.push_str(&" ".repeat(pad + 2));
            }
        }
        out.trim_end().to_owned()
    };
    let mut lines = vec![line(headers.to_vec())];
    for row in rows {
        lines.push(line(row.iter().map(String::as_str).collect()));
    }
    lines.join("\n")
}

/// The table `doppel list` prints.
#[must_use]
pub fn list(report: &ListReport) -> String {
    if report.entries.is_empty() {
        return "No instances yet. Create one with `doppel create --name <NAME>`.".to_owned();
    }
    let dash = || "-".to_owned();
    let rows: Vec<Vec<String>> = report
        .entries
        .iter()
        .map(|e| {
            let mut status = e.status.label().to_owned();
            if let Some(detail) = &e.status_detail {
                status.push_str(&format!(" ({detail})"));
            }
            vec![
                e.name.clone(),
                e.slug.clone(),
                e.built_from_version.clone().unwrap_or_else(dash),
                e.base_version.clone().unwrap_or_else(dash),
                status,
                if e.update_check { "on" } else { "off" }.to_owned(),
                e.app_path.display().to_string(),
            ]
        })
        .collect();
    table(
        &[
            "NAME",
            "SLUG",
            "BUILT FROM",
            "BASE",
            "STATUS",
            "UPDATES",
            "APP",
        ],
        &rows,
    )
}

/// The table `doppel list --kept` prints.
#[must_use]
pub fn kept(entries: &[KeptEntry]) -> String {
    if entries.is_empty() {
        return "No deleted instances to restore. (Deleting an instance with its data kept makes it show up here.)"
            .to_owned();
    }
    let rows: Vec<Vec<String>> = entries
        .iter()
        .map(|e| {
            let data = if e.data_exists {
                e.data_dir.display().to_string()
            } else {
                format!(
                    "{} (data folder missing, forget only)",
                    e.data_dir.display()
                )
            };
            vec![
                e.name.clone(),
                e.slug.clone(),
                e.id.clone(),
                e.deleted_at.clone(),
                data,
            ]
        })
        .collect();
    table(&["NAME", "SLUG", "ID", "DELETED", "DATA FOLDER"], &rows)
}

fn marker(status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Pass => "ok  ",
        CheckStatus::Warn => "warn",
        CheckStatus::Fail => "FAIL",
    }
}

fn check_line(check: &Check, name_width: usize) -> String {
    format!(
        "  [{}] {:<name_width$}  {}",
        marker(check.status),
        check.name,
        check.detail
    )
}

/// The report `doppel doctor` prints.
#[must_use]
pub fn doctor(report: &DoctorReport) -> String {
    let mut scopes: Vec<&str> = Vec::new();
    for check in &report.checks {
        if !scopes.contains(&check.scope.as_str()) {
            scopes.push(&check.scope);
        }
    }
    let name_width = report
        .checks
        .iter()
        .map(|c| c.name.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for scope in scopes {
        let title = if scope == "global" {
            "Environment".to_owned()
        } else {
            format!("Instance {scope:?}")
        };
        out.push_str(&title);
        out.push('\n');
        for check in report.checks.iter().filter(|c| c.scope == scope) {
            out.push_str(&check_line(check, name_width));
            out.push('\n');
        }
        out.push('\n');
    }
    let (failed, warnings) = (report.failed(), report.warnings());
    out.push_str(&if failed == 0 {
        format!("All checks passed ({warnings} warning(s)).")
    } else {
        format!("{failed} check(s) failed, {warnings} warning(s).")
    });
    out
}

/// The lines `doppel settings get` prints.
#[must_use]
pub fn settings(view: &SettingsView) -> String {
    let rows = [
        vec![
            "base-app-path".to_owned(),
            view.base_app_path
                .as_ref()
                .map_or_else(|| "auto".to_owned(), |p| p.display().to_string()),
        ],
        vec!["signing".to_owned(), view.signing.clone()],
        vec!["max-instances".to_owned(), view.max_instances.to_string()],
        vec![
            "default-update-check".to_owned(),
            if view.default_update_check {
                "on"
            } else {
                "off"
            }
            .to_owned(),
        ],
        vec![
            "check-app-updates".to_owned(),
            if view.check_app_updates { "on" } else { "off" }.to_owned(),
        ],
    ];
    rows.iter()
        .map(|r| format!("{:<22}{}", r[0], r[1]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The one-line description of the state of the local certificate.
#[must_use]
pub fn local_signing_line(status: &LocalSigningStatus) -> String {
    match status {
        LocalSigningStatus::Missing => "not set up".to_owned(),
        LocalSigningStatus::Present { sha1, expires } => format!(
            "ready ({sha1}{})",
            expires
                .as_ref()
                .map_or_else(String::new, |date| format!(", valid until {date}"))
        ),
        LocalSigningStatus::Untrusted { sha1 } => {
            format!("needs trust ({sha1}): run `doppel signing setup`")
        }
        LocalSigningStatus::Expiring {
            sha1,
            expires,
            days_left,
        } => {
            let when = expires.as_deref().unwrap_or("soon");
            if *days_left > 0 {
                format!("expires on {when} ({sha1})")
            } else {
                format!("expired on {when} ({sha1})")
            }
        }
    }
}

/// The lines `doppel signing status` prints.
#[must_use]
pub fn signing(view: &SigningView) -> String {
    let mut lines = vec![
        format!("{:<22}{}", "signing setting", view.setting),
        format!(
            "{:<22}{}",
            "Doppel Local Signing",
            local_signing_line(&view.local)
        ),
        format!(
            "{:<22}{}",
            "ready to sign",
            if view.ready { "yes" } else { "no" }
        ),
    ];
    if view.identities.is_empty() {
        lines.push(format!("{:<22}none found", "other identities"));
    } else {
        for (i, identity) in view.identities.iter().enumerate() {
            let label = if i == 0 { "other identities" } else { "" };
            lines.push(format!("{label:<22}{} ({})", identity.name, identity.sha1));
        }
    }
    if let Some(note) = &view.note {
        lines.push(String::new());
        lines.push(format!("note: {note}"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::list::{ListEntry, Status};
    use doppel_core::IconSpec;

    fn entry(name: &str, status: Status, built: Option<&str>) -> ListEntry {
        ListEntry {
            id: "id".into(),
            name: name.into(),
            slug: name.to_lowercase(),
            bundle_id: "b".into(),
            app_path: format!("/Apps/{name}.app").into(),
            data_dir: "/d".into(),
            built_from_version: built.map(str::to_owned),
            base_version: Some("2.0.0".into()),
            skipped_version: None,
            status,
            status_detail: None,
            update_check: status != Status::Outdated,
            claude_config_dir: None,
            icon: IconSpec::default(),
        }
    }

    #[test]
    fn the_list_is_an_aligned_table() {
        let report = ListReport {
            base_version: Some(doppel_core::Version::parse("2.0.0").unwrap()),
            entries: vec![
                entry("Work", Status::UpToDate, Some("2.0.0")),
                entry("Personal account", Status::Outdated, Some("1.5.0")),
                entry("Gone", Status::MissingApp, None),
            ],
        };
        let text = list(&report);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("NAME "));
        let slug_col = lines[0].find("SLUG").unwrap();
        assert_eq!(lines[1].find("work").unwrap(), slug_col);
        assert_eq!(lines[2].find("personal account").unwrap(), slug_col);
        assert!(lines[1].contains("up to date"));
        assert!(lines[2].contains("outdated") && lines[2].contains("off"));
        assert!(lines[3].contains("missing app") && lines[3].contains("  -  "));
        assert!(lines[1].ends_with("/Apps/Work.app"));
    }

    #[test]
    fn an_empty_list_says_how_to_start() {
        let report = ListReport {
            base_version: None,
            entries: vec![],
        };
        assert!(list(&report).contains("doppel create"));
    }

    #[test]
    fn broken_instances_show_the_reason() {
        let mut broken = entry("Work", Status::Broken, Some("2.0.0"));
        broken.status_detail = Some("Claude-bin is missing".into());
        let text = list(&ListReport {
            base_version: None,
            entries: vec![broken],
        });
        assert!(text.contains("broken (Claude-bin is missing)"), "{text}");
    }

    #[test]
    fn the_doctor_report_groups_checks_and_summarizes() {
        let check = |scope: &str, name: &str, status, detail: &str| Check {
            scope: scope.into(),
            name: name.into(),
            status,
            detail: detail.into(),
        };
        let report = DoctorReport {
            checks: vec![
                check(
                    "global",
                    "official Claude app",
                    CheckStatus::Pass,
                    "/A/Claude.app",
                ),
                check("Work", "launcher", CheckStatus::Fail, "missing"),
                check("Work", "version", CheckStatus::Warn, "old"),
            ],
            native_hosts: vec![],
        };
        let text = doctor(&report);
        assert!(text.starts_with("Environment\n  [ok  ] official Claude app"));
        assert!(text.contains("Instance \"Work\"\n  [FAIL] launcher"));
        assert!(text.ends_with("1 check(s) failed, 1 warning(s)."));
        let fine = DoctorReport {
            checks: vec![check("global", "x", CheckStatus::Pass, "")],
            native_hosts: vec![],
        };
        assert!(doctor(&fine).ends_with("All checks passed (0 warning(s))."));
    }

    #[test]
    fn settings_are_printed_one_per_line() {
        let text = settings(&SettingsView {
            base_app_path: None,
            signing: "doppel-local".into(),
            max_instances: 10,
            default_update_check: true,
            check_app_updates: false,
        });
        assert_eq!(
            text,
            "base-app-path         auto\nsigning               doppel-local\nmax-instances         10\ndefault-update-check  on\ncheck-app-updates     off"
        );
    }

    #[test]
    fn signing_status_lines_name_every_state() {
        use crate::ops::signing::SigningView;
        let line = |status: LocalSigningStatus| local_signing_line(&status);
        assert_eq!(line(LocalSigningStatus::Missing), "not set up");
        assert_eq!(
            line(LocalSigningStatus::Present {
                sha1: "AB".into(),
                expires: Some("2046-12-02".into())
            }),
            "ready (AB, valid until 2046-12-02)"
        );
        assert!(
            line(LocalSigningStatus::Untrusted { sha1: "AB".into() })
                .contains("doppel signing setup")
        );
        assert_eq!(
            line(LocalSigningStatus::Expiring {
                sha1: "AB".into(),
                expires: Some("2027-01-15".into()),
                days_left: 3
            }),
            "expires on 2027-01-15 (AB)"
        );
        assert!(
            line(LocalSigningStatus::Expiring {
                sha1: "AB".into(),
                expires: None,
                days_left: -1
            })
            .starts_with("expired")
        );

        let view = SigningView {
            setting: "doppel-local".into(),
            local: LocalSigningStatus::Missing,
            identities: vec![doppel_core::SigningIdentity {
                name: "Apple Development: <name>".into(),
                sha1: "CD".into(),
            }],
            ready: false,
            note: Some("run `doppel signing setup`".into()),
        };
        let text = signing(&view);
        assert!(
            text.contains("signing setting       doppel-local"),
            "{text}"
        );
        assert!(text.contains("Doppel Local Signing  not set up"), "{text}");
        assert!(text.contains("ready to sign         no"), "{text}");
        assert!(text.contains("Apple Development: <name> (CD)"), "{text}");
        assert!(text.contains("note: run `doppel signing setup`"), "{text}");
    }
}
