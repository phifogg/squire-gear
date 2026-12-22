//! The command line.

/// `--screenshot PATH [ZONE [edit [perkey|rainbow|raindrop]] [nobytes]]`: save the window as PNG and quit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    /// Where the PNG goes.
    pub path: String,
    /// `keyboard`, or a zone of either page (`logo`, `dpi`, `kb_power`, ...); `None`: the window as it opens.
    pub zone: Option<String>,
    /// `edit`: a sample edit, not sent, with its bytes; `perkey`, `rainbow`, `raindrop`: which one on the keyboard;
    /// `nobytes`.
    pub flags: Vec<String>,
}

/// The switches the window takes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Show protocol.json's captures; no device is read.
    pub demo: bool,
    /// The plain stage (cards, no drawing) for every model.
    pub plain: bool,
    /// The core's log lines on stderr.
    pub debug: bool,
    /// Development aid.
    pub screenshot: Option<Screenshot>,
}

impl Options {
    /// Parse the arguments after the program's name.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--demo" => options.demo = true,
                "--plain" => options.plain = true,
                "--debug" => options.debug = true,
                "--screenshot" => {
                    let path = args.next().ok_or("--screenshot needs a path")?;
                    let zone = args.next_if(|a| !a.starts_with("--"));
                    let flags = std::iter::from_fn(|| args.next_if(|a| !a.starts_with("--"))).collect();
                    options.screenshot = Some(Screenshot { path, zone, flags });
                }
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        Options::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn switches_and_the_screenshot() {
        assert_eq!(parse(""), Ok(Options::default()));
        let o = parse("--demo --screenshot a.png kb_power --plain").unwrap();
        assert!(o.demo && o.plain && !o.debug);
        let shot = o.screenshot.unwrap();
        assert_eq!((shot.path.as_str(), shot.zone.as_deref()), ("a.png", Some("kb_power")));
        assert_eq!(
            parse("--screenshot a.png --demo").unwrap().screenshot.unwrap().zone,
            None
        );
        let shot = parse("--screenshot a.png keyboard edit perkey --demo")
            .unwrap()
            .screenshot;
        assert_eq!(shot.unwrap().flags, ["edit", "perkey"]);
        assert!(parse("--screenshot").is_err());
        assert!(parse("--apply").is_err());
    }
}
