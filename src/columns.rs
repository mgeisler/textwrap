//! Functionality for wrapping text into columns.

use alloc::string::String;
use alloc::vec::Vec;

use crate::core::display_width;
use crate::{Options, wrap};

/// Wrap text into columns with a given total width.
///
/// The `left_gap`, `middle_gap` and `right_gap` arguments specify the
/// strings to insert before, between, and after the columns. The
/// total width of all columns and all gaps is specified using the
/// `total_width_or_options` argument. This argument can simply be an
/// integer if you want to use default settings when wrapping, or it
/// can be an [`Options`] value if you want to customize the wrapping.
///
/// If the columns are narrow, it is recommended to set
/// [`Options::break_words`] to `true` to prevent words from
/// protruding into the margins.
///
/// The per-column width is computed like this:
///
/// ```
/// # let (left_gap, middle_gap, right_gap) = ("", "", "");
/// # let columns = 2;
/// # let options = textwrap::Options::new(80);
/// let inner_width = options.width
///     - textwrap::core::display_width(left_gap)
///     - textwrap::core::display_width(right_gap)
///     - textwrap::core::display_width(middle_gap) * (columns - 1);
/// let column_width = inner_width / columns;
/// ```
///
/// The `text` is wrapped using [`wrap()`] and the given `options`
/// argument, but the width is overwritten with the computed
/// `column_width`.
///
/// # Panics
///
/// Panics if `columns` is zero.
///
/// # Examples
///
/// ```
/// use textwrap::wrap_columns;
///
/// let text = "\
/// This is an example text, which is wrapped into three columns. \
/// Notice how the final column can be shorter than the others.";
///
/// #[cfg(feature = "smawk")]
/// assert_eq!(wrap_columns(text, 3, 50, "| ", " | ", " |"),
///            vec!["| This is       | into three    | column can be  |",
///                 "| an example    | columns.      | shorter than   |",
///                 "| text, which   | Notice how    | the others.    |",
///                 "| is wrapped    | the final     |                |"]);
///
/// // Without the `smawk` feature, the middle column is a little more uneven:
/// #[cfg(not(feature = "smawk"))]
/// assert_eq!(wrap_columns(text, 3, 50, "| ", " | ", " |"),
///            vec!["| This is an    | three         | column can be  |",
///                 "| example text, | columns.      | shorter than   |",
///                 "| which is      | Notice how    | the others.    |",
///                 "| wrapped into  | the final     |                |"]);
pub fn wrap_columns<'a, Opt>(
    text: &str,
    columns: usize,
    total_width_or_options: Opt,
    left_gap: &str,
    middle_gap: &str,
    right_gap: &str,
) -> Vec<String>
where
    Opt: Into<Options<'a>>,
{
    assert!(columns > 0);

    let mut options: Options = total_width_or_options.into();

    let inner_width = inner_width(options.width, columns, left_gap, middle_gap, right_gap);

    let column_width = core::cmp::max(inner_width / columns, 1);
    options.width = column_width;
    // The columns use `column_width * columns` of the inner width. The
    // last column absorbs the leftover so the columns fill `inner_width`
    // exactly. The subtraction is saturating because `column_width` is
    // clamped up to 1, which can make the product exceed `inner_width`
    // when the columns do not fit. The multiplication is saturating
    // because `columns` is unbounded.
    let last_column_padding =
        " ".repeat(inner_width.saturating_sub(column_width.saturating_mul(columns)));
    let wrapped_lines = wrap(text, options);
    let lines_per_column =
        wrapped_lines.len() / columns + usize::from(wrapped_lines.len() % columns > 0);
    let mut lines = Vec::new();
    for line_no in 0..lines_per_column {
        let mut line = String::from(left_gap);
        for column_no in 0..columns {
            match wrapped_lines.get(line_no + column_no * lines_per_column) {
                Some(column_line) => {
                    line.push_str(column_line);
                    line.push_str(
                        &" ".repeat(column_width.saturating_sub(display_width(column_line))),
                    );
                }
                None => {
                    line.push_str(&" ".repeat(column_width));
                }
            }
            if column_no == columns - 1 {
                line.push_str(&last_column_padding);
            } else {
                line.push_str(middle_gap);
            }
        }
        line.push_str(right_gap);
        lines.push(line);
    }

    lines
}

/// Compute the width left for the columns themselves, i.e., the total
/// width minus the width of the gaps.
///
/// The multiplication is saturating because `columns` is unbounded and
/// the combined width of the middle gaps can thus exceed `usize::MAX`.
/// Nothing is lost by saturating: such a product is larger than
/// `width`, so the subtraction saturates to zero either way.
fn inner_width(
    width: usize,
    columns: usize,
    left_gap: &str,
    middle_gap: &str,
    right_gap: &str,
) -> usize {
    width
        .saturating_sub(display_width(left_gap))
        .saturating_sub(display_width(right_gap))
        .saturating_sub(display_width(middle_gap).saturating_mul(columns - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn wrap_columns_empty_text() {
        assert_eq!(wrap_columns("", 1, 10, "| ", "", " |"), vec!["|        |"]);
    }

    #[test]
    fn wrap_columns_single_column() {
        assert_eq!(
            wrap_columns("Foo", 3, 30, "| ", " | ", " |"),
            vec!["| Foo    |        |          |"]
        );
    }

    #[test]
    fn wrap_columns_uneven_columns() {
        // The gaps take up a total of 5 columns, so the columns are
        // (21 - 5)/4 = 4 columns wide:
        assert_eq!(
            wrap_columns("Foo Bar Baz Quux", 4, 21, "|", "|", "|"),
            vec!["|Foo |Bar |Baz |Quux|"]
        );
        // As the total width increases, the last column absorbs the
        // excess width:
        assert_eq!(
            wrap_columns("Foo Bar Baz Quux", 4, 24, "|", "|", "|"),
            vec!["|Foo |Bar |Baz |Quux   |"]
        );
        // Finally, when the width is 25, the columns can be resized
        // to a width of (25 - 5)/4 = 5 columns:
        assert_eq!(
            wrap_columns("Foo Bar Baz Quux", 4, 25, "|", "|", "|"),
            vec!["|Foo  |Bar  |Baz  |Quux |"]
        );
    }

    #[test]
    #[cfg(all(feature = "unicode-width", feature = "smawk"))]
    fn wrap_columns_with_emojis() {
        assert_eq!(
            wrap_columns(
                "Words and a few emojis 😍 wrapped in ⓶ columns",
                2,
                30,
                "✨ ",
                " ⚽ ",
                " 👀"
            ),
            vec![
                "✨ Words      ⚽ wrapped in 👀",
                "✨ and a few  ⚽ ⓶ columns  👀",
                "✨ emojis 😍  ⚽            👀"
            ]
        );
    }

    #[test]
    #[cfg(all(feature = "unicode-width", not(feature = "smawk")))]
    fn wrap_columns_with_emojis_without_smawk() {
        assert_eq!(
            wrap_columns(
                "Words and a few emojis 😍 wrapped in ⓶ columns",
                2,
                30,
                "✨ ",
                " ⚽ ",
                " 👀"
            ),
            vec![
                "✨ Words and  ⚽ wrapped in 👀",
                "✨ a few      ⚽ ⓶ columns  👀",
                "✨ emojis 😍  ⚽            👀"
            ]
        );
    }

    #[test]
    fn wrap_columns_big_gaps() {
        // The column width shrinks to 1 because the gaps take up all
        // the space.
        assert_eq!(
            wrap_columns("xyz", 2, 10, "----> ", " !!! ", " <----"),
            vec![
                "----> x !!! z <----", //
                "----> y !!!   <----"
            ]
        );
    }

    #[test]
    fn wrap_columns_last_column_absorbs_excess() {
        // The inner width is 8 and each of the 3 columns is 8/3 = 2
        // wide, so the columns use 6 of the 8 available columns. The
        // last column must absorb the remaining 2 so that every line
        // spans the full requested width.
        let lines = wrap_columns("a b c d e f", 3, 8, "", "", "");
        assert_eq!(lines, vec!["a c e   ", "b d f   "]);
        for line in &lines {
            assert_eq!(display_width(line), 8);
        }
    }

    #[test]
    #[should_panic]
    fn wrap_columns_panic_with_zero_columns() {
        wrap_columns("", 0, 10, "", "", "");
    }

    #[test]
    fn wrap_columns_word_wider_than_column() {
        // With `break_words` disabled, a word that is wider than the
        // column protrudes into the margin. The padding for such a
        // line is zero, not a negative number.
        let options = Options::new(16).break_words(false);
        assert_eq!(
            wrap_columns("Hello supercalifragilistic", 2, options, "|", "|", "|"),
            vec!["|Hello |supercalifragilistic |"]
        );
    }

    #[test]
    #[cfg(feature = "unicode-width")]
    fn wrap_columns_grapheme_wider_than_column() {
        // A double-width grapheme cannot be broken down to fit a
        // column of width 1, so it protrudes just like a long word.
        assert_eq!(
            wrap_columns("\u{4f60}\u{597d}", 2, 2, "", "", ""),
            vec!["\u{4f60}\u{597d}"]
        );
    }

    #[test]
    fn inner_width_with_normal_gaps() {
        // The gaps take up a total of 5 columns.
        assert_eq!(inner_width(21, 4, "|", "|", "|"), 16);
    }

    #[test]
    fn inner_width_with_huge_number_of_columns() {
        // The combined width of the middle gaps overflows a `usize`,
        // which leaves no room at all for the columns. The number of
        // columns is chosen so that a wrapping multiplication would
        // wrap all the way around to zero.
        assert_eq!(inner_width(80, usize::MAX / 2 + 2, "", "xx", ""), 0);
    }
}
