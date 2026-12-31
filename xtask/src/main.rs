//! Project automation: `cargo xtask <command>`.
//!
//! Commands:
//! - `ci`    – rustfmt check, clippy (`-D warnings`) and all tests, as in CI
//! - `fmt`   – format the workspace
//! - `lint`  – clippy for all targets with `-D warnings`
//! - `test`  – run all tests
//! - `dist`  – release build (icon and version info required on Windows); copies `susi`, `susi-cli`,
//!   `README.md` and `CHANGELOG.md` to `dist/` and builds the user guide into `dist/help/` (without
//!   mdbook only a warning, unless `SUSI_REQUIRE_HELP` is set, as in the release build)
//! - `help`  – user guide (`docs/user`, mdBook): updates `theme/icons.css` from `assets/icons`,
//!   scans the translation project `susi-help.slp` (source: the pages `src/*.md`) and builds all
//!   languages into `target/help/<lang>/`, the translated pages with susi-core into
//!   `target/help-src/<lang>/` first; `--check` fails if `icons.css` or the project was out of date
//!   (CI). Requires mdbook 0.5 (see `MDBOOK_HINT`)
//! - `sbom`  – CycloneDX SBOM (JSON) of `susi` and `susi-cli` for the host platform into `dist/`
//!   (`susi.cdx.json`, `susi-cli.cdx.json`; requires `cargo install cargo-cyclonedx --locked`)
//! - `icons` – renders `assets/app-icon/susi.svg` to `susi.ico` (16–256 px) and `susi-256.png`
//! - `vscode` – VS Code extension (`apps/vscode`): builds `crates/wasm` as WebAssembly with its
//!   JavaScript bindings, checks and bundles the TypeScript, runs the tests in Node and packages
//!   `dist/susi-the-cat-<version>.vsix`; `--no-package` stops before the package. Requires Node,
//!   the target `wasm32-unknown-unknown` and wasm-bindgen-cli (see `WASM_BINDGEN_HINT`)
//! - `set-version <x.y.z>` – sets the workspace version in `Cargo.toml` and `Cargo.lock` (used by semantic-release)

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("ci") => ci(),
        Some("fmt") => cargo(&["fmt", "--all"]),
        Some("lint") => lint(),
        Some("test") => test(),
        Some("dist") => dist(),
        Some("help") => help(&args[1..]),
        Some("sbom") => sbom(),
        Some("icons") => icons(),
        Some("vscode") => vscode(&args[1..]),
        Some("set-version") => set_version(args.get(1).map(String::as_str)),
        _ => {
            eprintln!("usage: cargo xtask <ci|fmt|lint|test|dist|help [--check]|sbom|icons|vscode [--no-package]|set-version <x.y.z>>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The workspace root. `cargo run` sets `CARGO_MANIFEST_DIR` at run time as well; that value wins
/// over the compile-time one, so a binary shared via `CARGO_TARGET_DIR` works on its own checkout.
fn root() -> PathBuf {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    manifest_dir.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

fn cargo(args: &[&str]) -> Result {
    cargo_env(args, &[])
}

fn cargo_env(args: &[&str], env: &[(&str, &str)]) -> Result {
    let exe = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    eprintln!("> cargo {}", args.join(" "));
    let status = Command::new(exe).args(args).envs(env.iter().copied()).current_dir(root()).status().map_err(|e| format!("cargo could not be started: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("`cargo {}` failed ({status})", args.join(" "))) }
}

fn lint() -> Result {
    cargo(&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])
}

fn test() -> Result {
    cargo(&["test", "--workspace"])
}

fn ci() -> Result {
    cargo(&["fmt", "--all", "--check"])?;
    lint()?;
    test()
}

/// The applications shipped in `dist/` (package and executable names).
const APPS: [&str; 2] = ["susi", "susi-cli"];

fn dist() -> Result {
    // Release executables must carry the icon and version info (see apps/*/build.rs).
    cargo_env(&["build", "--release", "-p", "susi", "-p", "susi-cli"], &[("SUSI_REQUIRE_WINRES", "1")])?;
    let root = root();
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    for name in APPS {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let from = root.join("target").join("release").join(&file);
        let to = dist.join(&file);
        std::fs::copy(&from, &to).map_err(|e| format!("{} → {}: {e}", from.display(), to.display()))?;
        eprintln!("{}", to.display());
    }
    for file in ["README.md", "CHANGELOG.md"] {
        let from = root.join(file);
        if from.exists() {
            std::fs::copy(&from, dist.join(file)).map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    // The user guide of this version next to the executables: `F1` opens it before the online help.
    match build_help(&dist.join("help")) {
        Err(e) if std::env::var_os("SUSI_REQUIRE_HELP").is_none() => eprintln!("xtask: warning: dist/ has no user guide: {e}"),
        result => result?,
    }
    Ok(())
}

/// Languages of the user guide with their titles (the book title is not a text of the pages).
/// English is written in `docs/user/src`, the other languages are translated in the Susi project
/// `docs/user/susi-help.slp`.
const HELP_LANGUAGES: [(&str, &str); 2] = [("en", "Susi the CAT {version} – User guide"), ("de", "Susi the CAT {version} – Benutzerhandbuch")];
/// Path of the online help (GitHub Pages: https://mcpride.github.io/susi-the-cat/).
const HELP_SITE: &str = "/susi-the-cat/";
const MDBOOK_HINT: &str = "mdbook 0.5 is required: cargo install mdbook --version 0.5.4 --locked";

fn help_dir() -> PathBuf {
    root().join("docs").join("user")
}

fn help(args: &[String]) -> Result {
    let check = match args {
        [] => false,
        [a] if a == "--check" => true,
        _ => return Err("usage: cargo xtask help [--check]".into()),
    };
    if update_icons_css()? && check {
        return Err("docs/user/theme/icons.css was out of date (now updated): commit it".into());
    }
    if update_help_project()? && check {
        return Err("docs/user/susi-help.slp was out of date (now updated): translate the new texts with Susi and commit it (docs/dev/user-guide.md)".into());
    }
    build_help(&root().join("target").join("help"))
}

fn mdbook(args: &[&str], env: &[(&str, &str)]) -> Result {
    eprintln!("> mdbook {}", args.join(" "));
    let status = Command::new("mdbook")
        .args(args)
        .envs(env.iter().copied())
        .current_dir(help_dir())
        .status()
        .map_err(|e| format!("mdbook could not be started ({e}); {MDBOOK_HINT}"))?;
    if status.success() { Ok(()) } else { Err(format!("`mdbook {}` failed ({status}); {MDBOOK_HINT}", args.join(" "))) }
}

/// The translation project of the user guide: a Markdown source with the pages `src/*.md`.
fn help_project() -> Result<susi_core::Project> {
    let path = help_dir().join("susi-help.slp");
    susi_core::slp::load(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Scans `susi-help.slp` for changed pages: new texts become new rows, changed ones keep their
/// translations for review. Saves the project if rows changed and returns whether they did.
fn update_help_project() -> Result<bool> {
    let mut p = help_project()?;
    let rep = susi_core::ops::scan_project(&mut p, None).map_err(|e| e.to_string())?;
    if !rep.errors.is_empty() {
        return Err(rep.errors.join("; "));
    }
    if rep.new + rep.changed + rep.unused == 0 {
        return Ok(false);
    }
    let path = help_dir().join("susi-help.slp");
    susi_core::slp::save(&mut p, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("{}: {} new, {} changed, {} unused rows", path.display(), rep.new, rep.changed, rep.unused);
    Ok(true)
}

/// Builds the pages of `lang` from `susi-help.slp` into the output directory of the project
/// (`target/help-src/<lang>/`), next to copies of the other files of `src/` (pictures), and
/// returns that directory: the book of the language.
fn translated_pages(p: &susi_core::Project, lang: &str) -> Result<PathBuf> {
    let src = help_dir().join("src");
    let si = p.sources.iter().position(|s| s.kind() == susi_core::SourceKind::Markdown).ok_or("docs/user/susi-help.slp has no Markdown source")?;
    let pages = susi_core::ops::output_path(p, si, &src.join("SUMMARY.md"), lang).and_then(|f| f.parent().map(Path::to_path_buf));
    let pages = pages.ok_or("docs/user/susi-help.slp has no output directory")?;
    let _ = std::fs::remove_dir_all(&pages);
    copy_files(&src, &pages, &|p| p.extension().is_none_or(|x| x != "md"))?;
    let rep = susi_core::ops::build_project(p, &[lang.to_string()], Some(&[si]));
    if !rep.errors.is_empty() {
        return Err(rep.errors.join("; "));
    }
    eprintln!("{} ({} pages)", pages.display(), rep.written.len() + rep.unchanged.len());
    Ok(pages)
}

/// Copies the files of `from` for which `wanted` holds into `to`, subdirectories included.
fn copy_files(from: &Path, to: &Path, wanted: &dyn Fn(&Path) -> bool) -> Result {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_files(&path, &target, wanted)?;
        } else if wanted(&path) {
            std::fs::copy(&path, &target).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Writes `docs/user/theme/icons.css`: for every icon of the app (`assets/icons/<name>.svg`) a rule
/// `.icon.<name>` with the SVG as data URL. The guide shows them as `<span class="icon <name>"></span>`
/// (see `susi.css`); browsers do not load masks from files of the offline help (`file://`), so the
/// SVGs cannot be files of the book. Returns whether the file changed.
fn update_icons_css() -> Result<bool> {
    let dir = root().join("assets").join("icons");
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names: Vec<String> = entries.flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".svg").map(str::to_string)).collect();
    names.sort();
    let mut css = String::from("/* The icons of the app (assets/icons) for the user guide, see susi.css. Generated by `cargo xtask help`. */\n");
    for name in names {
        let path = dir.join(format!("{name}.svg"));
        let svg = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        css.push_str(&format!(".icon.{name} {{ --icon: url(\"{}\"); }}\n", svg_data_url(&svg)));
    }
    let path = help_dir().join("theme").join("icons.css");
    if std::fs::read_to_string(&path).is_ok_and(|old| old == css) {
        return Ok(false);
    }
    std::fs::write(&path, css).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("{}", path.display());
    Ok(true)
}

/// `svg` as data URL in a CSS string: on one line, `"` as `'`, and `<`, `>`, `#` and `%` encoded.
fn svg_data_url(svg: &str) -> String {
    let flat = svg.split_whitespace().collect::<Vec<_>>().join(" ").replace("> <", "><");
    let mut url = String::from("data:image/svg+xml,");
    for c in flat.chars() {
        match c {
            '"' => url.push('\''),
            '<' => url.push_str("%3C"),
            '>' => url.push_str("%3E"),
            '#' => url.push_str("%23"),
            '%' => url.push_str("%25"),
            c => url.push(c),
        }
    }
    url
}

/// Builds the user guide in every language into `out/<lang>/`, plus `out/index.html` choosing
/// the language of the browser (the start page of the online help). English is the book in
/// `docs/user/src`, every other language a book of the translated pages.
fn build_help(out: &Path) -> Result {
    let project = help_project()?;
    for (lang, title) in HELP_LANGUAGES {
        let dir = out.join(lang);
        let title = title.replace("{version}", env!("CARGO_PKG_VERSION"));
        let site = format!("{HELP_SITE}{lang}/");
        let pages = if lang == "en" { None } else { Some(translated_pages(&project, lang)?.to_string_lossy().to_string()) };
        let mut env = vec![("MDBOOK_BOOK__LANGUAGE", lang), ("MDBOOK_BOOK__TITLE", title.as_str()), ("MDBOOK_OUTPUT__HTML__SITE_URL", site.as_str())];
        if let Some(pages) = &pages {
            env.push(("MDBOOK_BOOK__SRC", pages.as_str()));
        }
        eprintln!("Building mdbook with the following environment: {env:?}");
        mdbook(&["build", "-d", &dir.to_string_lossy()], &env)?;
        eprintln!("{}", dir.display());
    }
    let from = help_dir().join("language-select.html");
    std::fs::copy(&from, out.join("index.html")).map_err(|e| format!("{}: {e}", from.display()))?;
    Ok(())
}

/// The version of the crate `wasm-bindgen` in Cargo.toml: both must be the same.
const WASM_BINDGEN_HINT: &str = "wasm-bindgen 0.2.131 is required: cargo install wasm-bindgen-cli --version 0.2.131 --locked";

/// Runs a program in `dir`. The commands of npm are scripts, which Windows starts only in a shell.
fn run(dir: &Path, program: &str, args: &[&str], hint: &str) -> Result {
    eprintln!("> {program} {}", args.join(" "));
    let mut command = if cfg!(windows) && matches!(program, "npm" | "npx") {
        let mut c = Command::new("cmd");
        c.args(["/C", program]);
        c
    } else {
        Command::new(program)
    };
    let status = command.args(args).current_dir(dir).status().map_err(|e| format!("{program} could not be started ({e}); {hint}"))?;
    if status.success() { Ok(()) } else { Err(format!("`{program} {}` failed ({status}); {hint}", args.join(" "))) }
}

fn vscode(args: &[String]) -> Result {
    const NODE_HINT: &str = "Node.js 24 or newer is required";
    let package = match args {
        [] => true,
        [a] if a == "--no-package" => false,
        _ => return Err("usage: cargo xtask vscode [--no-package]".into()),
    };
    let root = root();
    let dir = root.join("apps").join("vscode");
    cargo(&["build", "-p", "susi-wasm", "--lib", "--profile", "wasm", "--target", "wasm32-unknown-unknown"])
        .map_err(|e| format!("{e}; the target is required: rustup target add wasm32-unknown-unknown"))?;
    let wasm = "target/wasm32-unknown-unknown/wasm/susi_wasm.wasm";
    run(&root, "wasm-bindgen", &["--target", "web", "--out-dir", "apps/vscode/pkg", wasm], WASM_BINDGEN_HINT)?;
    if !dir.join("node_modules").is_dir() {
        run(&dir, "npm", &["ci", "--no-audit", "--no-fund"], NODE_HINT)?;
    }
    for script in ["check", "build", "test"] {
        run(&dir, "npm", &["run", "--silent", script], NODE_HINT)?;
    }
    if !package {
        return Ok(());
    }
    // Files of the repository that belong into the package.
    for file in ["CHANGELOG.md", "LICENSE-MIT", "LICENSE-APACHE"] {
        std::fs::copy(root.join(file), dir.join(file)).map_err(|e| format!("{file}: {e}"))?;
    }
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    let version = env!("CARGO_PKG_VERSION");
    let vsix = format!("../../dist/susi-the-cat-{version}.vsix");
    // The version in package.json stays 0.0.0: the workspace version is the only one to maintain.
    run(&dir, "npx", &["vsce", "package", version, "--no-update-package-json", "--no-git-tag-version", "--no-dependencies", "--out", &vsix], NODE_HINT)
}

/// Directories of the workspace members (`members` in Cargo.toml: `crates/*`, the crates in `apps/`, `xtask`).
fn member_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("xtask")];
    for group in ["crates", "apps"] {
        let entries = std::fs::read_dir(root.join(group)).into_iter().flatten().flatten();
        dirs.extend(entries.map(|e| e.path()).filter(|p| p.join("Cargo.toml").is_file()));
    }
    dirs
}

/// CycloneDX SBOM per application with cargo-cyclonedx: the dependencies built for the host
/// platform (the release target in CI) with versions, licenses and checksums; build dependencies
/// are listed with scope "excluded", dev-dependencies not at all.
fn sbom() -> Result {
    let root = root();
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    // Reproducible: the time of the checked-out commit instead of the current time.
    let epoch = std::env::var("SOURCE_DATE_EPOCH").ok().or_else(|| {
        let out = Command::new("git").args(["log", "-1", "--format=%ct"]).current_dir(&root).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    });
    let env: Vec<(&str, &str)> = epoch.iter().map(|e| ("SOURCE_DATE_EPOCH", e.as_str())).collect();
    cargo_env(&["cyclonedx", "--format", "json", "--spec-version", "1.6", "--quiet"], &env)
        .map_err(|e| format!("{e}; cargo-cyclonedx is required: cargo install cargo-cyclonedx --locked"))?;
    // cargo-cyclonedx writes `<package>.cdx.json` next to the manifest of every workspace member.
    for dir in member_dirs(&root) {
        for path in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()) {
            let Some(package) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".cdx.json")) else { continue };
            if APPS.contains(&package) {
                let to = dist.join(format!("{package}.cdx.json"));
                std::fs::rename(&path, &to).map_err(|e| format!("{} → {}: {e}", path.display(), to.display()))?;
                eprintln!("{}", to.display());
            } else {
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
    }
    match APPS.iter().map(|a| dist.join(format!("{a}.cdx.json"))).find(|p| !p.is_file()) {
        Some(missing) => Err(format!("{} was not created", missing.display())),
        None => Ok(()),
    }
}

fn set_version(version: Option<&str>) -> Result {
    let version = version.ok_or("usage: cargo xtask set-version <x.y.z>")?;
    if !is_semver(version) {
        return Err(format!("`{version}` is not a semantic version (x.y.z[-pre][+build])"));
    }
    let root = root();
    for (file, bump) in [("Cargo.toml", bump_manifest as fn(&str, &str) -> Result<String>), ("Cargo.lock", bump_lock)] {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::write(&path, bump(&text, version)?).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("{}: {version}", path.display());
    }
    Ok(())
}

fn is_semver(v: &str) -> bool {
    let ident = |s: &str| !s.is_empty() && s.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let (rest, build) = v.split_once('+').map_or((v, None), |(r, b)| (r, Some(b)));
    let (core, pre) = rest.split_once('-').map_or((rest, None), |(c, p)| (c, Some(p)));
    let numbers: Vec<&str> = core.split('.').collect();
    numbers.len() == 3
        && numbers.iter().all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && (n.len() == 1 || !n.starts_with('0')))
        && pre.is_none_or(ident)
        && build.is_none_or(ident)
}

/// Replaces the value of a `version = "..."` line, keeping indentation and line ending.
fn replace_version_line(line: &str, version: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("version")?.trim_start().strip_prefix('=')?.trim();
    if !rest.starts_with('"') {
        return None;
    }
    let indent = &line[..line.len() - line.trim_start().len()];
    let ending = if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    Some(format!("{indent}version = \"{version}\"{ending}"))
}

/// Sets `version` in the `[workspace.package]` table of the workspace manifest.
fn bump_manifest(text: &str, version: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let (mut in_table, mut done) = (false, false);
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_table = trimmed == "[workspace.package]";
        }
        match replace_version_line(line, version).filter(|_| in_table && !done) {
            Some(new) => {
                out.push_str(&new);
                done = true;
            }
            None => out.push_str(line),
        }
    }
    if done { Ok(out) } else { Err("Cargo.toml: no `version` in [workspace.package]".into()) }
}

/// Sets the version of every local package in `Cargo.lock`: the workspace members are the
/// `[[package]]` entries without a `source`.
fn bump_lock(text: &str, version: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let blocks = text.split_inclusive('\n').fold(Vec::<Vec<&str>>::new(), |mut blocks, line| {
        if line.trim() == "[[package]]" || blocks.is_empty() {
            blocks.push(Vec::new());
        }
        if let Some(block) = blocks.last_mut() {
            block.push(line);
        }
        blocks
    });
    for block in blocks {
        let local = block.first().is_some_and(|l| l.trim() == "[[package]]") && !block.iter().any(|l| l.starts_with("source = "));
        for line in block {
            match replace_version_line(line, version).filter(|_| local && line.starts_with("version")) {
                Some(new) => {
                    out.push_str(&new);
                    count += 1;
                }
                None => out.push_str(line),
            }
        }
    }
    if count > 0 { Ok(out) } else { Err("Cargo.lock: no workspace packages found".into()) }
}

/// Pixel sizes in `susi.ico`: the Windows shell picks 16–48 for lists and menus, 256 for large tiles.
const ICO_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

fn render_png(tree: &resvg::usvg::Tree, size: u32) -> Result<Vec<u8>> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).ok_or("invalid icon size")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|e| format!("PNG {size} px: {e}"))
}

fn icons() -> Result {
    let dir = root().join("assets").join("app-icon");
    let svg = std::fs::read(dir.join("susi.svg")).map_err(|e| format!("susi.svg: {e}"))?;
    let tree = resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()).map_err(|e| format!("susi.svg: {e}"))?;
    let mut ico = ico::IconDir::new(ico::ResourceType::Icon);
    for size in ICO_SIZES {
        let image = ico::IconImage::read_png(std::io::Cursor::new(render_png(&tree, size)?)).map_err(|e| format!("{size} px: {e}"))?;
        ico.add_entry(ico::IconDirEntry::encode(&image).map_err(|e| format!("{size} px: {e}"))?);
    }
    let path = dir.join("susi.ico");
    let file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    ico.write(file).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("{}", path.display());
    let path = dir.join("susi-256.png");
    std::fs::write(&path, render_png(&tree, 256)?).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("{}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{bump_lock, bump_manifest, is_semver, svg_data_url};

    #[test]
    fn svg_as_data_url() {
        let svg = "<svg\r\n  xmlns=\"http://www.w3.org/2000/svg\"\r\n  fill=\"#fff\"\r\n>\r\n  <path d=\"M7 11V7\" />\r\n</svg>\r\n";
        assert_eq!(svg_data_url(svg), "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' fill='%23fff' %3E%3Cpath d='M7 11V7' /%3E%3C/svg%3E");
    }

    #[test]
    fn semver_validation() {
        for ok in ["0.2.0", "1.10.3", "1.0.0-rc.1", "1.0.0-alpha-2+build.5"] {
            assert!(is_semver(ok), "{ok}");
        }
        for bad in ["", "1.0", "1.0.0.0", "01.0.0", "1.0.x", "v1.0.0", "1.0.0-", "1.0.0-a..b", "1.0.0 "] {
            assert!(!is_semver(bad), "{bad}");
        }
    }

    #[test]
    fn manifest_bump_only_touches_workspace_package() {
        let text = "[workspace]\r\nmembers = []\r\n\r\n[workspace.package]\r\nversion = \"0.2.0\"\r\nedition = \"2024\"\r\n\r\n[workspace.dependencies]\r\nfoo = { version = \"1\" }\r\n";
        let out = bump_manifest(text, "0.3.0").unwrap();
        assert_eq!(out, text.replace("version = \"0.2.0\"", "version = \"0.3.0\""));
        assert!(bump_manifest("[package]\nversion = \"1.0.0\"\n", "2.0.0").is_err());
    }

    #[test]
    fn lock_bump_only_touches_local_packages() {
        let text = "version = 4\n\n[[package]]\nname = \"anyhow\"\nversion = \"0.2.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"susi\"\nversion = \"0.2.0\"\ndependencies = [\n \"anyhow\",\n]\n";
        let out = bump_lock(text, "1.0.0").unwrap();
        assert!(out.starts_with("version = 4\n"));
        assert!(out.contains("name = \"anyhow\"\nversion = \"0.2.0\"\n"));
        assert!(out.contains("name = \"susi\"\nversion = \"1.0.0\"\n"));
        assert_eq!(out.len(), text.len());
    }
}
