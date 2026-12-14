//! Name and banner. Everything that carries the product name lives here, so
//! it can be replaced in one place.

pub const NAME: &str = "Moritz Edit";
pub const COMMAND: &str = "mzed";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where `mzed update` gets the installer from.
#[cfg(unix)]
pub const INSTALL_URL: &str =
    "https://raw.githubusercontent.com/MadeByMoritz/MoritzEdit/main/install.sh";
/// Address that forwards to the page of the latest release.
#[cfg(windows)]
pub const LATEST_URL: &str = "https://github.com/MadeByMoritz/MoritzEdit/releases/latest";
/// The Windows installer of the latest release.
#[cfg(windows)]
pub const MSI_URL: &str =
    "https://github.com/MadeByMoritz/MoritzEdit/releases/latest/download/mzed-windows-x86_64.msi";

/// The Made by Moritz colours (red, green, blue).
pub const VIOLET: (u8, u8, u8) = (0x7B, 0x4D, 0xFF);
pub const PINK: (u8, u8, u8) = (0xFF, 0x3D, 0x81);
pub const YELLOW: (u8, u8, u8) = (0xFF, 0xC2, 0x33);
pub const BLUE: (u8, u8, u8) = (0x19, 0xC3, 0xF5);

/// Letter shapes of the banner, 4 pixel rows each; drawn two rows per text
/// line with half-block characters.
fn glyph(c: char) -> [&'static str; 4] {
    match c {
        'M' => ["#...#", "##.##", "#.#.#", "#...#"],
        'O' => [".##.", "#..#", "#..#", ".##."],
        'R' => ["###.", "#..#", "###.", "#..#"],
        'I' => ["###", ".#.", ".#.", "###"],
        'T' => ["###", ".#.", ".#.", ".#."],
        'Z' => ["####", "..#.", ".#..", "####"],
        'E' => ["###", "##.", "#..", "###"],
        'D' => ["###.", "#..#", "#..#", "###."],
        _ => ["..", "..", "..", ".."],
    }
}

fn big(word: &str) -> [String; 2] {
    let mut rows = [String::new(), String::new()];
    for c in word.to_uppercase().chars() {
        let g = glyph(c);
        for (r, row) in rows.iter_mut().enumerate() {
            let (top, bottom) = (g[2 * r].as_bytes(), g[2 * r + 1].as_bytes());
            for i in 0..top.len() {
                row.push(match (top[i] == b'#', bottom[i] == b'#') {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                });
            }
            row.push(' ');
        }
    }
    rows
}

/// The name in large letters, two lines of text; each word separately so
/// that the words can have different colours.
pub fn banner() -> Vec<[String; 2]> {
    NAME.split(' ').map(big).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_rows_have_equal_width() {
        let words = banner();
        assert_eq!(words.len(), 2);
        for w in &words {
            assert_eq!(w[0].chars().count(), w[1].chars().count());
        }
        let total: usize = words.iter().map(|w| w[0].chars().count() + 2).sum();
        assert!(total > 30 && total < 60, "banner width {total}");
    }
}
