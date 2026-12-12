//! The command line: `618wow list`, `update`, `install <link>` and `backup`
//! run without a window, against the install the window would open, and
//! keep what they change where the window reads it. Anything else on the
//! command line (a folder) opens the window.

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::{
    backup, ops,
    source::{self, Channel, Check, Keys},
    storage::{self, StoredSettings},
    wow::{self, Addon, Flavor, Install},
};

/// The subcommands, and the flags that print about the app.
const COMMANDS: [&str; 9] = [
    "list",
    "update",
    "install",
    "backup",
    "help",
    "-h",
    "--help",
    "--version",
    "-V",
];

const HELP: &str = "\
Usage:
  618wow list                      [--install <folder>] [--flavor <flavor>]
  618wow update (--all | <addon>…) [--install <folder>] [--flavor <flavor>]
  618wow install <link>            [--install <folder>] [--flavor <flavor>]
  618wow backup                    [--install <folder>] [--flavor <flavor>]
  618wow help | -h | --help        618wow --version | -V
  618wow [<folder>]                opens the window

  list     The addons, a line each: name, version, source, and what to know.
  update   Updates every addon with an update (--all), or the ones named.
  install  Installs the addon a CurseForge, WoWInterface, GitHub or Wago page links to.
  backup   Backs up the settings (WTF) as a zip in 618wow-backups.

  --install  A World of Warcraft folder, or a folder in one; else the one
             the window opens.
  --flavor   forever, retail, classic, classicera or anniversary.
";

/// What a command line asks for, besides its subcommand.
#[derive(Default)]
struct Asked {
    install: Option<PathBuf>,
    flavor: Option<Flavor>,
    all: bool,
    /// The words that are no flags.
    rest: Vec<String>,
}

/// Runs the subcommand `args` (the command line without the program) name,
/// and says its exit code. `None` unless `args[0]` is a subcommand.
pub(crate) fn run(args: Vec<String>) -> Option<u8> {
    if !COMMANDS.contains(&args.first()?.as_str()) {
        return None;
    }
    drop(env_logger::try_init());
    let stdout = io::stdout();
    let stderr = io::stderr();
    let (mut out, mut err) = (stdout.lock(), stderr.lock());
    let Some(support) = nsh_engine::support_dir() else {
        drop(writeln!(
            err,
            "error: no home directory to read the settings from."
        ));
        return Some(1);
    };
    Some(run_in(
        &args,
        &support.join(crate::APP_ID),
        &mut out,
        &mut err,
    ))
}

/// Runs the subcommand `args` name against the storage in `data_dir`,
/// printing to `out` and `err`. 0: done; 1: something failed; 2: the
/// command line is wrong.
fn run_in(args: &[String], data_dir: &Path, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let Some((command, rest)) = args.split_first() else {
        return usage(err);
    };
    match command.as_str() {
        "help" | "-h" | "--help" => {
            drop(write!(out, "{HELP}"));
            return 0;
        }
        "--version" | "-V" => {
            drop(writeln!(out, "618wow {}", env!("CARGO_PKG_VERSION")));
            return 0;
        }
        _ => {}
    }
    let Some(asked) = parse(rest) else {
        return usage(err);
    };
    let fits = match command.as_str() {
        "list" | "backup" => asked.rest.is_empty() && !asked.all,
        "install" => asked.rest.len() == 1 && !asked.all,
        "update" => asked.all != !asked.rest.is_empty(),
        _ => false,
    };
    if !fits {
        return usage(err);
    }

    storage::open_direct(data_dir);
    let done = run_on(command, &asked, out, err);
    storage::close_direct();
    match done {
        Ok(code) => code,
        Err(why) => {
            drop(writeln!(err, "error: {why}"));
            1
        }
    }
}

/// Prints how the command line goes, for a wrong one.
fn usage(err: &mut dyn Write) -> u8 {
    drop(write!(err, "{HELP}"));
    2
}

/// The flags and words of `args`; `None` for an unknown flag or one
/// without its value.
fn parse(args: &[String]) -> Option<Asked> {
    let mut asked = Asked::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--install" => asked.install = Some(PathBuf::from(args.next()?)),
            "--flavor" => {
                let name = args.next()?.to_lowercase();
                asked.flavor = Some(
                    Flavor::ALL
                        .into_iter()
                        .find(|flavor| flavor.dir().replace('_', "") == name)?,
                );
            }
            "--all" => asked.all = true,
            flag if flag.starts_with("--") => return None,
            word => asked.rest.push(word.to_owned()),
        }
    }
    Some(asked)
}

/// Runs `command` on the install asked for, with the storage open.
fn run_on(
    command: &str,
    asked: &Asked,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<u8, String> {
    let settings = storage::load_settings();
    let install = pick_install(asked, &settings)?;
    say(out, &install.label());
    let keys = Keys {
        curseforge: settings.curseforge_key.clone(),
        github: settings.github_token.clone(),
        wago: settings.wago_key.clone(),
        off: settings.sites_off.clone(),
    };
    match command {
        "list" => list(&install, &keys, out),
        "update" => update(&install, &keys, settings.channel, asked, out, err),
        "install" => install_link(&install, &keys, settings.channel, &asked.rest[0], out),
        "backup" => {
            let made = backup::make(&install.flavor_dir(), &backup::stamp())?;
            say(out, &made.path.display().to_string());
            Ok(0)
        }
        _ => Ok(2),
    }
}

/// Prints `line`.
fn say(out: &mut dyn Write, line: &str) {
    drop(writeln!(out, "{line}"));
}

/// The install `asked` names, else the one the window opens: the one open
/// last, else the first found.
fn pick_install(asked: &Asked, settings: &StoredSettings) -> Result<Install, String> {
    let roots: Vec<PathBuf> = match &asked.install {
        Some(path) => vec![
            wow::root_of(path)
                .ok_or_else(|| format!("No World of Warcraft install in {}.", path.display()))?,
        ],
        None => settings
            .roots
            .iter()
            .map(PathBuf::from)
            .chain(wow::find_roots())
            .collect(),
    };
    let installs: Vec<Install> = wow::installs(&roots)
        .into_iter()
        .filter(|install| asked.flavor.is_none_or(|flavor| install.flavor == flavor))
        .collect();
    installs
        .iter()
        .find(|install| settings.active.as_deref() == Some(install.key().as_str()))
        .or(installs.first())
        .cloned()
        .ok_or_else(|| "No World of Warcraft install found; name one with --install.".to_owned())
}

/// The install's addons, as grouped by what the app keeps about them.
fn addons_of(install: &Install) -> Result<Vec<Addon>, String> {
    let tracked = storage::load_tracked(&install.key());
    wow::scan(&install.addons_dir(), install.flavor)
        .map(|folders| wow::group(folders, &tracked))
        .map_err(|error| format!("Unable to read the addons: {error}."))
}

/// `says`, or `—` when it is empty.
fn or_dash(says: &str) -> &str {
    if says.is_empty() { "—" } else { says }
}

/// `618wow list`: a line each, tab-separated.
fn list(install: &Install, keys: &Keys, out: &mut dyn Write) -> Result<u8, String> {
    let tracked = storage::load_tracked(&install.key());
    for addon in addons_of(install)? {
        let held = tracked.get(&addon.id);
        let source = source::source_of(&addon, held, keys).map_or("—", |kind| kind.tag());
        let mut line = format!("{}\t{}\t{source}", addon.name, or_dash(&addon.version));
        if held.is_some_and(|held| held.ignored) {
            line.push_str("\tignored");
        }
        if !addon.made_for(install.flavor) {
            line.push_str("\tno toc");
        }
        say(out, &line);
    }
    Ok(0)
}

/// `618wow update`: every addon with an update (`--all`), or the ones
/// named, one after another.
fn update(
    install: &Install,
    keys: &Keys,
    channel: Channel,
    asked: &Asked,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<u8, String> {
    let key = install.key();
    let mut addons = addons_of(install)?;
    let mut tracked = storage::load_tracked(&key);
    let named: Vec<&Addon> = asked
        .rest
        .iter()
        .map(|name| {
            addons
                .iter()
                .find(|addon| {
                    addon.id.eq_ignore_ascii_case(name) || addon.name.eq_ignore_ascii_case(name)
                })
                .ok_or_else(|| format!("No addon named {name}."))
        })
        .collect::<Result<_, _>>()?;
    let named: Vec<String> = named.into_iter().map(|addon| addon.id.clone()).collect();

    match source::identify(
        &install.addons_dir(),
        &addons,
        &tracked,
        keys,
        &Default::default(),
    ) {
        Ok(found) if !found.is_empty() => {
            storage::update_tracked(&key, |held| held.extend(found.iter().cloned()));
            (addons, tracked) = source::adopted(&addons, &tracked, &found);
        }
        Ok(_) => {}
        Err(why) => drop(writeln!(err, "warning: {why}")),
    }
    let found = source::discover(&addons, &tracked, install.flavor, keys, channel);
    if !found.is_empty() {
        storage::update_tracked(&key, |held| held.extend(found.iter().cloned()));
        (addons, tracked) = source::adopted(&addons, &tracked, &found);
    }
    let checks = source::check(&addons, &tracked, install.flavor, keys, channel);

    let mut targets = Vec::new();
    let mut failed = 0;
    for (id, check) in checks {
        let Some(addon) = addons.iter().find(|addon| addon.id == id) else {
            continue;
        };
        let wanted = asked.all || named.contains(&id);
        if !wanted {
            continue;
        }
        match check {
            Check::Update(latest) => targets.push((addon, *latest)),
            _ if asked.all => {}
            Check::Ignored => say(out, &format!("{}: ignored.", addon.name)),
            Check::UpToDate(_) => say(out, &format!("{}: up to date.", addon.name)),
            Check::Unavailable(why) => say(out, &format!("{}: {why}", addon.name)),
            Check::Failed(why) => {
                say(out, &format!("{}: failed: {why}", addon.name));
                failed += 1;
            }
        }
    }
    if targets.is_empty() {
        say(out, "Everything is up to date.");
        return Ok(u8::from(failed > 0));
    }

    let mut updated = 0;
    for (addon, latest) in targets {
        if latest.download_url.is_none() {
            let page = latest.page_url.as_deref().unwrap_or("—");
            say(
                out,
                &format!(
                    "{}: {} is kept off other apps: {page}",
                    addon.name, latest.version
                ),
            );
            failed += 1;
            continue;
        }
        match ops::update(install, addon, tracked.get(&addon.id), &latest) {
            Ok(entry) => {
                storage::update_tracked(&key, |held| {
                    held.insert(addon.id.clone(), entry.clone());
                });
                tracked.insert(addon.id.clone(), entry);
                say(
                    out,
                    &format!(
                        "{}  {} -> {}",
                        addon.name,
                        or_dash(&addon.version),
                        latest.version
                    ),
                );
                updated += 1;
            }
            Err(why) => {
                say(out, &format!("{}: failed: {why}", addon.name));
                failed += 1;
            }
        }
    }
    let counted = if updated == 1 {
        "1 addon".to_owned()
    } else {
        format!("{updated} addons")
    };
    if failed == 0 {
        say(out, &format!("Updated {counted}."));
        Ok(0)
    } else {
        say(out, &format!("Updated {counted}, {failed} failed."));
        Ok(1)
    }
}

/// `618wow install <link>`.
fn install_link(
    install: &Install,
    keys: &Keys,
    channel: Channel,
    link: &str,
    out: &mut dyn Write,
) -> Result<u8, String> {
    let key = install.key();
    let tracked = storage::load_tracked(&key);
    let added = ops::install_link(install, link, keys, &tracked, channel)?;
    storage::update_tracked(&key, |held| {
        held.insert(added.id.clone(), added.tracked.clone());
    });
    say(
        out,
        &format!(
            "Installed {} {} ({}).",
            added.id,
            added.latest.version,
            added.latest.source.label()
        ),
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A `World of Warcraft` folder whose Forever AddOns folder holds an
    /// addon that names no site.
    fn install() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("World of Warcraft");
        let addons = root.join("_forever_/Interface/AddOns");
        fs::create_dir_all(addons.join("Plain")).unwrap();
        fs::write(
            addons.join("Plain/Plain.toc"),
            "## Title: Plain Addon\n## Version: 1.0\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("_forever_/WTF")).unwrap();
        (dir, root)
    }

    /// Runs `args` against the storage in `data`: the exit code, and what
    /// it printed and printed as errors.
    fn run(args: &[&str], data: &Path) -> (u8, String, String) {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_in(&args, data, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn list_prints_the_install_then_an_addon_a_line() {
        let (dir, root) = install();
        let data = dir.path().join("data");
        let root = root.display().to_string();
        let (code, out, err) = run(&["list", "--install", &root], &data);
        assert_eq!(code, 0, "{err}");
        let mut lines = out.lines();
        assert!(lines.next().unwrap().starts_with("Forever · "), "{out}");
        // Its TOC file names no interface: none of Forever's.
        assert!(
            out.lines()
                .any(|line| line == "Plain Addon\t1.0\t—\tno toc"),
            "{out}"
        );
    }

    #[test]
    fn a_wrong_command_line_or_a_missing_install_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (code, _, err) = run(&["update"], &data);
        assert_eq!(code, 2);
        assert!(err.starts_with("Usage:"), "{err}");
        assert_eq!(run(&["list", "--nope"], &data).0, 2);
        assert_eq!(run(&["install"], &data).0, 2);

        let empty = dir.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        let (code, _, err) = run(&["list", "--install", &empty.display().to_string()], &data);
        assert_eq!(code, 1);
        assert!(
            err.starts_with("error: No World of Warcraft install in"),
            "{err}"
        );
        assert_eq!(super::run(vec!["/some/folder".to_owned()]), None);
        assert_eq!(super::run(Vec::new()), None);
    }

    #[test]
    fn backup_prints_the_zip_it_made() {
        let (dir, root) = install();
        let data = dir.path().join("data");
        let root = root.display().to_string();
        let (code, out, err) = run(&["backup", "--install", &root], &data);
        assert_eq!(code, 0, "{err}");
        let zip = PathBuf::from(out.lines().nth(1).unwrap());
        assert!(zip.is_file(), "{out}");
        assert!(
            zip.starts_with(
                dir.path()
                    .join("World of Warcraft/_forever_/618wow-backups")
            )
        );
    }
}
