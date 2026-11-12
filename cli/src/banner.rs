//! The RustForge banner shown by the command line client.
//!
//! The glyph mirrors the official logo: a pointy topped hexagon drawn with
//! Unicode box drawing characters, carrying the `R` monogram in the middle.
//!
//! It is deliberately **monochrome** - the banner contains no ANSI escape
//! sequences at all, so it renders identically in every terminal, in CI logs
//! and when the output is redirected into a file or a pipe.

/// The RustForge hexagonal `R` monogram.
pub const BANNER: &str = concat!(
    "      ╱╲\n",
    "     ╱  ╲\n",
    "    ╱    ╲\n",
    "   │      │\n",
    "   │  R   │\n",
    "   │      │\n",
    "    ╲    ╱\n",
    "     ╲  ╱\n",
    "      ╲╱\n",
);

/// The tagline printed underneath the banner.
pub const TAGLINE: &str = "RustForge AI - self-hosted Rust AI engine and autonomous agent server";

/// The banner together with the tagline.
pub fn banner() -> String {
    format!("{BANNER}\n{TAGLINE}\n")
}

/// Print the banner and the tagline to standard output.
pub fn print_banner() {
    print!("{}", banner());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_is_monochrome() {
        // No escape sequences may leak into the banner.
        assert!(!BANNER.contains('\u{1b}'));
        assert!(!TAGLINE.contains('\u{1b}'));
    }

    #[test]
    fn banner_is_a_symmetric_hexagon() {
        let lines: Vec<String> = BANNER.lines().map(str::to_string).collect();
        assert_eq!(lines.len(), 9);

        // The shape tapers towards the top and the bottom, the middle band
        // being the widest one.
        let widths: Vec<usize> = lines.iter().map(|line| line.chars().count()).collect();
        assert_eq!(widths, vec![8, 9, 10, 11, 11, 11, 10, 9, 8]);

        // The bottom half mirrors the top half: the diagonal glyphs swap
        // direction, everything else stays in place.
        let swap = |c: char| match c {
            '╱' => '╲',
            '╲' => '╱',
            other => other,
        };
        for index in 0..=4 {
            let top: String = lines[index].chars().map(swap).collect();
            let bottom: String = lines[lines.len() - 1 - index].clone();
            assert_eq!(top, bottom, "row {index} is not mirrored");
        }
    }

    #[test]
    fn banner_carries_the_monogram() {
        assert!(BANNER.contains('R'));
    }
}
