//! Functions for wrapping text.

use alloc::borrow::{Cow, ToOwned};
use alloc::string::String;
use alloc::vec::Vec;

use crate::core::{Word, break_words, display_width, skip_ansi_escape_sequence};
use crate::word_separators::SHY;
use crate::word_splitters::split_words_at;
use crate::{Options, WordSplitter};

/// Wrap a line of text at a given width.
///
/// The result is a vector of lines. Each line is of type [`Cow<'_,
/// str>`](Cow), which means that the line will borrow from the input
/// `&str` if possible. The lines do not have trailing whitespace,
/// including a final `'\n'`. Please use [`fill()`](crate::fill()) if
/// you need a [`String`] instead.
///
/// With the default word splitter, a soft hyphen (U+00AD) becomes
/// a `-` when used to break a word and disappears otherwise.
///
/// The easiest way to use this function is to pass an integer for
/// `width_or_options`:
///
/// ```
/// use textwrap::wrap;
///
/// let lines = wrap("Memory safety without garbage collection.", 15);
/// assert_eq!(lines, &[
///     "Memory safety",
///     "without garbage",
///     "collection.",
/// ]);
/// ```
///
/// If you need to customize the wrapping, you can pass an [`Options`]
/// instead of an `usize`:
///
/// ```
/// use textwrap::{wrap, Options};
///
/// let options = Options::new(15)
///     .initial_indent("- ")
///     .subsequent_indent("  ");
/// let lines = wrap("Memory safety without garbage collection.", &options);
/// assert_eq!(lines, &[
///     "- Memory safety",
///     "  without",
///     "  garbage",
///     "  collection.",
/// ]);
/// ```
///
/// # Optimal-Fit Wrapping
///
/// By default, `wrap` will try to ensure an even right margin by
/// finding breaks that avoid short lines. We call this an
/// “optimal-fit algorithm” since the line breaks are computed by
/// considering all possible line breaks. The alternative is a
/// “first-fit algorithm” which simply accumulates words until they no
/// longer fit on the line.
///
/// As an example, using the first-fit algorithm to wrap the famous
/// Hamlet quote “To be, or not to be: that is the question” in a
/// narrow column with room for only 10 characters looks like this:
///
/// ```
/// # use textwrap::{WrapAlgorithm::FirstFit, Options, wrap};
/// #
/// # let lines = wrap("To be, or not to be: that is the question",
/// #                  Options::new(10).wrap_algorithm(FirstFit));
/// # assert_eq!(lines.join("\n") + "\n", "\
/// To be, or
/// not to be:
/// that is
/// the
/// question
/// # ");
/// ```
///
/// Notice how the second to last line is quite narrow because
/// “question” was too large to fit? The greedy first-fit algorithm
/// doesn’t look ahead, so it has no other option than to put
/// “question” onto its own line.
///
/// With the optimal-fit wrapping algorithm, the previous lines are
/// shortened slightly in order to make the word “is” move onto the
/// second to last line:
///
/// ```
/// # #[cfg(feature = "smawk")] {
/// # use textwrap::{Options, WrapAlgorithm, wrap};
/// #
/// # let lines = wrap(
/// #     "To be, or not to be: that is the question",
/// #     Options::new(10).wrap_algorithm(WrapAlgorithm::new_optimal_fit())
/// # );
/// # assert_eq!(lines.join("\n") + "\n", "\
/// To be,
/// or not to
/// be: that
/// is the
/// question
/// # "); }
/// ```
///
/// Please see [`WrapAlgorithm`](crate::WrapAlgorithm) for details on
/// the choices.
///
/// # Examples
///
/// The returned iterator yields lines of type `Cow<'_, str>`. If
/// possible, the wrapped lines will borrow from the input string. For
/// example, with hanging indentation, the first line can borrow from
/// the input, but the subsequent lines become owned strings:
///
/// ```
/// use std::borrow::Cow::{Borrowed, Owned};
/// use textwrap::{wrap, Options};
///
/// let options = Options::new(15).subsequent_indent("....");
/// let lines = wrap("Wrapping text all day long.", &options);
/// let annotated = lines
///     .iter()
///     .map(|line| match line {
///         Borrowed(text) => format!("[Borrowed] {}", text),
///         Owned(text) => format!("[Owned]    {}", text),
///     })
///     .collect::<Vec<_>>();
/// assert_eq!(
///     annotated,
///     &[
///         "[Borrowed] Wrapping text",
///         "[Owned]    ....all day",
///         "[Owned]    ....long.",
///     ]
/// );
/// ```
///
/// ## Leading and Trailing Whitespace
///
/// As a rule, leading whitespace (indentation) is preserved and
/// trailing whitespace is discarded.
///
/// In more detail, when wrapping words into lines, words are found
/// by splitting the input text on space characters. One or more
/// spaces (shown here as “␣”) are attached to the end of each word:
///
/// ```text
/// "Foo␣␣␣bar␣baz" -> ["Foo␣␣␣", "bar␣", "baz"]
/// ```
///
/// These words are then put into lines. The interword whitespace is
/// preserved, unless the lines are wrapped so that the `"Foo␣␣␣"`
/// word falls at the end of a line:
///
/// ```
/// use textwrap::wrap;
///
/// assert_eq!(wrap("Foo   bar baz", 10), vec!["Foo   bar", "baz"]);
/// assert_eq!(wrap("Foo   bar baz", 8), vec!["Foo", "bar baz"]);
/// ```
///
/// Notice how the trailing whitespace is removed in both cases: in the
/// first example, `"bar␣"` becomes `"bar"` and in the second case
/// `"Foo␣␣␣"` becomes `"Foo"`.
///
/// Leading whitespace is preserved when the following word fits on
/// the first line. To understand this, consider how words are found
/// in a text with leading spaces:
///
/// ```text
/// "␣␣foo␣bar" -> ["␣␣", "foo␣", "bar"]
/// ```
///
/// When put into lines, the indentation is preserved if `"foo"` fits
/// on the first line, otherwise you end up with an empty line:
///
/// ```
/// use textwrap::wrap;
///
/// assert_eq!(wrap("  foo bar", 8), vec!["  foo", "bar"]);
/// assert_eq!(wrap("  foo bar", 4), vec!["", "foo", "bar"]);
/// ```
pub fn wrap<'a, Opt>(text: &str, width_or_options: Opt) -> Vec<Cow<'_, str>>
where
    Opt: Into<Options<'a>>,
{
    let options: Options = width_or_options.into();
    let line_ending_str = options.line_ending.as_str();

    let mut lines = Vec::new();
    for line in text.split(line_ending_str) {
        wrap_single_line(line, &options, &mut lines);
    }

    lines
}

pub(crate) fn wrap_single_line<'a>(
    line: &'a str,
    options: &Options<'_>,
    lines: &mut Vec<Cow<'a, str>>,
) {
    let indent = if lines.is_empty() {
        options.initial_indent
    } else {
        options.subsequent_indent
    };
    if line.len() < options.width && indent.is_empty() && !line.contains(SHY) {
        if options.preserve_trailing_space {
            lines.push(Cow::from(line));
        } else {
            lines.push(Cow::from(line.trim_end_matches(' ')));
        }
    } else {
        wrap_single_line_slow_path(line, options, lines)
    }
}

struct Escape<'a> {
    offset: usize,
    sequence: &'a str,
    after_marker: bool,
}

impl Escape<'_> {
    fn resets_color(&self) -> bool {
        self.sequence
            .strip_prefix("\x1b[")
            .and_then(|s| s.strip_suffix('m'))
            .is_some_and(|s| s.split(';').all(|p| matches!(p, "" | "0" | "39" | "49")))
    }
}

/// Use the same byte offsets for Unicode, hard and soft breaks. Keep
/// ANSI sequences out of the layout text and restore them verbatim.
fn remove_soft_hyphens(line: &str, split: bool) -> (Cow<'_, str>, Vec<usize>, Vec<Escape<'_>>) {
    if !line.contains(SHY) {
        return (Cow::Borrowed(line), Vec::new(), Vec::new());
    }

    let mut text = String::with_capacity(line.len());
    let mut breaks = Vec::new();
    let mut escapes = Vec::new();
    let mut in_word = false;
    let mut pending = false;
    let mut chars = line.char_indices();
    while let Some((idx, ch)) = chars.next() {
        if skip_ansi_escape_sequence(ch, &mut chars.by_ref().map(|(_, ch)| ch)) {
            escapes.push(Escape {
                offset: text.len(),
                sequence: &line[idx..chars.offset()],
                after_marker: pending,
            });
        } else if ch == SHY {
            pending = split && in_word;
        } else {
            in_word = !ch.is_whitespace();
            // Don't separate a zero-width accent from its base.
            if pending && in_word && display_width(&line[idx..chars.offset()]) > 0 {
                breaks.push(text.len());
            }
            pending = false;
            text.push(ch);
        }
    }
    // Leave ANSI placement to the normal wrapping path when possible.
    // OSC payloads can themselves contain spaces, hyphens or U+00AD.
    if breaks.is_empty()
        && !escapes.is_empty()
        && escapes
            .iter()
            .all(|esc| !esc.sequence.starts_with("\x1b]") && !esc.sequence.contains(SHY))
    {
        return (Cow::Owned(line.replace(SHY, "")), breaks, Vec::new());
    }
    (Cow::Owned(text), breaks, escapes)
}

/// Wrap a single line of text.
///
/// This is taken when `line` is longer than `options.width`.
pub(crate) fn wrap_single_line_slow_path<'a>(
    line: &'a str,
    options: &Options<'_>,
    lines: &mut Vec<Cow<'a, str>>,
) {
    let initial_width = options
        .width
        .saturating_sub(display_width(options.initial_indent));
    let subsequent_width = options
        .width
        .saturating_sub(display_width(options.subsequent_indent));
    let split = !matches!(
        options.word_splitter,
        WordSplitter::NoHyphenation | WordSplitter::Custom(_)
    );
    let (line, breaks, escapes) = remove_soft_hyphens(line, split);
    let indent = if lines.is_empty() {
        options.initial_indent
    } else {
        options.subsequent_indent
    };
    if line.is_empty() && !escapes.is_empty() {
        let mut result = indent.to_owned();
        result.extend(escapes.into_iter().map(|esc| esc.sequence));
        lines.push(Cow::Owned(result));
        return;
    }
    if escapes.is_empty() && line.len() < options.width && indent.is_empty() {
        if let Cow::Owned(mut text) = line {
            if !options.preserve_trailing_space {
                text.truncate(text.trim_end_matches(' ').len());
            }
            lines.push(Cow::Owned(text));
            return;
        }
    }
    let mut escapes = escapes.into_iter().peekable();
    let words = options.word_separator.find_words(&line);
    // A discretionary break after an explicit newline must fit
    // beside the subsequent indent.
    let line_widths = if !breaks.is_empty() && !lines.is_empty() {
        [subsequent_width; 2]
    } else {
        [initial_width, subsequent_width]
    };
    let mut remaining = breaks.as_slice();
    let mut offset = 0;
    let custom =
        matches!(line, Cow::Owned(_)) && matches!(options.word_splitter, WordSplitter::Custom(_));
    let split_words = split_words_at(words, |word| {
        if remaining.is_empty() {
            let mut points = options.word_splitter.split_points(word);
            // Removing a marker can put a custom split at the very
            // end of the word. Keep the following whitespace intact.
            if custom && !word.whitespace.is_empty() {
                points.retain(|&pos| pos != word.len());
            }
            return points;
        }
        let start = offset;
        let end = start + word.len();
        offset = end + word.whitespace.len();
        if remaining[0] > end {
            return options.word_splitter.split_points(word);
        }
        let (marked, rest) = remaining.split_at(remaining.partition_point(|&pos| pos <= end));
        remaining = rest;
        // Explicit hyphenation takes precedence over a dictionary.
        let mut points: Vec<_> = marked.iter().map(|pos| pos - start).collect();
        if options.word_splitter == WordSplitter::HyphenSplitter && word.contains('-') {
            points.extend(options.word_splitter.split_points(word));
            points.sort_unstable();
            points.dedup();
        }
        points
    });
    let broken_words = if options.break_words {
        let mut broken_words = break_words(split_words, line_widths[1]);
        if !breaks.is_empty() {
            // A forced break can fill the entire line, leaving no
            // column for a discretionary hyphen. The first line can
            // have more space than the following lines.
            let mut end = 0;
            let mut first = line_widths[0];
            for word in &mut broken_words {
                end += word.len();
                if word.width >= subsequent_width.max(first) && breaks.binary_search(&end).is_ok() {
                    word.penalty = "";
                }
                end += word.whitespace.len();
                first = first.saturating_sub(word.width + word.whitespace.len());
            }
        }
        if !options.initial_indent.is_empty() {
            // Without this, the first word will always go into the
            // first line. However, since we break words based on the
            // _second_ line width, it can be wrong to unconditionally
            // put the first word onto the first line. An empty
            // zero-width word fixed this.
            broken_words.insert(0, Word::from(""));
        }
        broken_words
    } else {
        split_words.collect::<Vec<_>>()
    };

    let wrapped_words = options.wrap_algorithm.wrap(&broken_words, &line_widths);

    let mut idx = 0;
    for words in wrapped_words {
        let last_word = match words.last() {
            None => {
                lines.push(Cow::from(""));
                continue;
            }
            Some(word) => word,
        };

        // We assume here that all words are contiguous in `line`.
        // That is, the sum of their lengths should add up to the
        // length of `line`.
        let len = words
            .iter()
            .map(|word| word.len() + word.whitespace.len())
            .sum::<usize>();

        // The result is owned if we have indentation, otherwise we
        // can simply borrow an empty string.
        let mut result = if lines.is_empty() && !options.initial_indent.is_empty() {
            Cow::Owned(options.initial_indent.to_owned())
        } else if !lines.is_empty() && !options.subsequent_indent.is_empty() {
            Cow::Owned(options.subsequent_indent.to_owned())
        } else {
            // We can use an empty string here since string
            // concatenation for `Cow` preserves a borrowed value when
            // either side is empty.
            Cow::from("")
        };

        let end = if last_word.penalty.is_empty() && options.preserve_trailing_space {
            idx + len
        } else {
            idx + len - last_word.whitespace.len()
        };
        match &line {
            Cow::Borrowed(text) => result += &text[idx..end],
            Cow::Owned(text) => {
                let output = result.to_mut();
                let mut start = idx;
                let next = idx + len;
                while let Some(esc) = escapes.next_if(|esc| {
                    if esc.offset != next {
                        return esc.offset < next;
                    }
                    // Keep escapes on their original side of the hyphen.
                    next == text.len() || (!esc.after_marker && breaks.binary_search(&next).is_ok())
                }) {
                    let offset = esc.offset.min(end);
                    output.push_str(&text[start..offset]);
                    output.push_str(esc.sequence);
                    start = offset;
                }
                output.push_str(&text[start..end]);
            }
        }

        if !last_word.penalty.is_empty() {
            result.to_mut().push_str(last_word.penalty);
        }

        // Keep full and color resets ahead of the next line's indent.
        while let Some(esc) = escapes.next_if(|esc| esc.offset == idx + len && esc.resets_color()) {
            result.to_mut().push_str(esc.sequence);
        }

        lines.push(result);

        // Advance by the length of `result`, plus the length of
        // `last_word.whitespace` -- even if we had a penalty, we need
        // to skip over the whitespace.
        idx += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WordSeparator, WordSplitter, WrapAlgorithm};
    #[cfg(not(feature = "std"))]
    use alloc::{format, vec};

    #[cfg(feature = "hyphenation")]
    use hyphenation::{Language, Load, Standard};

    #[test]
    fn no_wrap() {
        assert_eq!(wrap("foo", 10), vec!["foo"]);
    }

    #[test]
    fn wrap_simple() {
        assert_eq!(wrap("foo bar baz", 5), vec!["foo", "bar", "baz"]);
    }

    #[test]
    fn to_be_or_not() {
        assert_eq!(
            wrap(
                "To be, or not to be, that is the question.",
                Options::new(10).wrap_algorithm(WrapAlgorithm::FirstFit)
            ),
            vec!["To be, or", "not to be,", "that is", "the", "question."]
        );
    }

    #[test]
    fn multiple_words_on_first_line() {
        assert_eq!(wrap("foo bar baz", 10), vec!["foo bar", "baz"]);
    }

    #[test]
    fn long_word() {
        assert_eq!(wrap("foo", 0), vec!["f", "o", "o"]);
    }

    #[test]
    fn long_words() {
        assert_eq!(wrap("foo bar", 0), vec!["f", "o", "o", "b", "a", "r"]);
    }

    #[test]
    fn max_width() {
        assert_eq!(wrap("foo bar", usize::MAX), vec!["foo bar"]);

        let text = "Hello there! This is some English text. \
                    It should not be wrapped given the extents below.";
        assert_eq!(wrap(text, usize::MAX), vec![text]);
    }

    #[test]
    fn leading_whitespace() {
        assert_eq!(wrap("  foo bar", 6), vec!["  foo", "bar"]);
    }

    #[test]
    fn leading_whitespace_empty_first_line() {
        // If there is no space for the first word, the first line
        // will be empty. This is because the string is split into
        // words like [" ", "foobar ", "baz"], which puts "foobar " on
        // the second line. We never output trailing whitespace
        assert_eq!(wrap(" foobar baz", 6), vec!["", "foobar", "baz"]);
    }

    #[test]
    fn trailing_whitespace() {
        // Whitespace is only significant inside a line. After a line
        // gets too long and is broken, the first word starts in
        // column zero and is not indented.
        assert_eq!(wrap("foo     bar     baz  ", 5), vec!["foo", "bar", "baz"]);
    }

    #[test]
    fn preserve_trailing_whitespace() {
        let options = Options::new(5).preserve_trailing_space(true);
        // Preserve the whitespace at the end of the line, allowing it
        // to overflow if it is just whitespaces.
        assert_eq!(
            wrap("foo     bar     baz  ", &options),
            vec!["foo     ", "bar     ", "baz  "]
        );
    }

    #[test]
    fn issue_99() {
        // We did not reset the in_whitespace flag correctly and did
        // not handle single-character words after a line break.
        assert_eq!(
            wrap("aaabbbccc x yyyzzzwww", 9),
            vec!["aaabbbccc", "x", "yyyzzzwww"]
        );
    }

    #[test]
    fn issue_129() {
        // The dash is an em-dash which takes up four bytes. We used
        // to panic since we tried to index into the character.
        let options = Options::new(1).word_separator(WordSeparator::AsciiSpace);
        assert_eq!(wrap("x – x", options), vec!["x", "–", "x"]);
    }

    #[test]
    fn wide_character_handling() {
        assert_eq!(wrap("Hello, World!", 15), vec!["Hello, World!"]);
        assert_eq!(
            wrap(
                "Ｈｅｌｌｏ, Ｗｏｒｌｄ!",
                Options::new(15).word_separator(WordSeparator::AsciiSpace)
            ),
            vec!["Ｈｅｌｌｏ,", "Ｗｏｒｌｄ!"]
        );

        // Wide characters are allowed to break if the
        // unicode-linebreak feature is enabled.
        #[cfg(feature = "unicode-linebreak")]
        assert_eq!(
            wrap(
                "Ｈｅｌｌｏ, Ｗｏｒｌｄ!",
                Options::new(15).word_separator(WordSeparator::UnicodeBreakProperties),
            ),
            vec!["Ｈｅｌｌｏ, Ｗ", "ｏｒｌｄ!"]
        );
    }

    #[test]
    #[cfg(feature = "unicode-width")]
    fn wrap_wide_characters_unicode_width() {
        // Wide characters occupy 2 columns each. This works in both std
        // and no_std environments with the unicode-width feature.
        let options = Options::new(8);
        assert_eq!(wrap("안녕하세요", &options), vec!["안녕하세", "요"]);
    }

    #[test]
    fn indent_empty_line() {
        // Previously, indentation was not applied to empty lines.
        // However, this is somewhat inconsistent and undesirable if
        // the indentation is something like a border ("| ") which you
        // want to apply to all lines, empty or not.
        let options = Options::new(10).initial_indent("!!!");
        assert_eq!(wrap("", &options), vec!["!!!"]);
    }

    #[test]
    fn indent_single_line() {
        let options = Options::new(10).initial_indent(">>>"); // No trailing space
        assert_eq!(wrap("foo", &options), vec![">>>foo"]);
    }

    #[test]
    fn indent_first_emoji() {
        let options = Options::new(10).initial_indent("👉👉");
        assert_eq!(
            wrap("x x x x x x x x x x x x x", &options),
            vec!["👉👉x x x", "x x x x x", "x x x x x"]
        );
    }

    #[test]
    fn indent_multiple_lines() {
        let options = Options::new(6).initial_indent("* ").subsequent_indent("  ");
        assert_eq!(
            wrap("foo bar baz", &options),
            vec!["* foo", "  bar", "  baz"]
        );
    }

    #[test]
    fn only_initial_indent_multiple_lines() {
        let options = Options::new(10).initial_indent("  ");
        assert_eq!(wrap("foo\nbar\nbaz", &options), vec!["  foo", "bar", "baz"]);
    }

    #[test]
    fn only_subsequent_indent_multiple_lines() {
        let options = Options::new(10).subsequent_indent("  ");
        assert_eq!(
            wrap("foo\nbar\nbaz", &options),
            vec!["foo", "  bar", "  baz"]
        );
    }

    #[test]
    fn indent_break_words() {
        let options = Options::new(5).initial_indent("* ").subsequent_indent("  ");
        assert_eq!(wrap("foobarbaz", &options), vec!["* foo", "  bar", "  baz"]);
    }

    #[test]
    fn initial_indent_break_words() {
        // This is a corner-case showing how the long word is broken
        // according to the width of the subsequent lines. The first
        // fragment of the word no longer fits on the first line,
        // which ends up being pure indentation.
        let options = Options::new(5).initial_indent("-->");
        assert_eq!(wrap("foobarbaz", &options), vec!["-->", "fooba", "rbaz"]);
    }

    #[test]
    fn hyphens() {
        assert_eq!(wrap("foo-bar", 5), vec!["foo-", "bar"]);
    }

    #[test]
    fn soft_hyphens() {
        let text = "A text with ex\u{ad}pli\u{ad}cit soft-hyp\u{ad}hens";
        assert_eq!(wrap(text, 80), vec!["A text with explicit soft-hyphens"]);
        assert_eq!(
            wrap(text, 18),
            vec!["A text with expli-", "cit soft-hyphens"]
        );
    }

    #[test]
    fn soft_hyphens_without_forced_breaks() {
        let options = Options::new(3).break_words(false);
        assert_eq!(wrap("ab\u{ad}cd", &options), vec!["ab-", "cd"]);
        let options = options.word_splitter(WordSplitter::NoHyphenation);
        assert_eq!(wrap("ab\u{ad}cd", &options), vec!["abcd"]);
        let options = options.word_splitter(WordSplitter::Custom(|_| vec![1]));
        assert_eq!(wrap("ab\u{ad}cd", options), vec!["a-", "bcd"]);
    }

    #[test]
    #[cfg(feature = "hyphenation")]
    fn soft_hyphens_override_dictionary_breaks() {
        let dictionary = Standard::from_embedded(Language::EnglishUS).unwrap();
        let options = Options::new(10)
            .break_words(false)
            .word_splitter(WordSplitter::Hyphenation(dictionary));
        assert_eq!(
            wrap("par\u{ad}ticipation", options),
            vec!["par-", "ticipation"]
        );
    }

    #[test]
    fn soft_hyphens_at_boundaries() {
        let options = Options::new(3).wrap_algorithm(WrapAlgorithm::FirstFit);
        assert_eq!(
            wrap("\u{ad}ab\u{ad}\u{ad}cd\u{ad}", options),
            vec!["ab-", "cd"]
        );
        assert_eq!(wrap("ab\u{ad}cd", 4), vec!["abcd"]);
        assert_eq!(wrap("ab\u{ad}cd", 2), vec!["ab", "cd"]);
        assert_eq!(wrap("a\u{ad}b", 1), vec!["a", "b"]);
        assert_eq!(wrap("\u{ad}", 0), vec![""]);
        let options = Options::new(3).subsequent_indent(" ");
        assert_eq!(wrap("ab\u{ad}cd", options), vec!["ab-", " cd"]);
    }

    #[test]
    fn soft_hyphens_with_color_and_wide_characters() {
        let text = "\x1b[31m界\u{ad}go\x1b[0m";
        assert_eq!(wrap(text, 3), vec!["\x1b[31m界-", "go\x1b[0m"]);
        let options = Options::new(3).word_separator(WordSeparator::AsciiSpace);
        assert_eq!(wrap(text, options), vec!["\x1b[31m界-", "go\x1b[0m"]);
    }

    #[test]
    fn soft_hyphens_next_to_ansi_sequences() {
        for forced in [false, true] {
            let options = Options::new(2).break_words(forced);
            assert_eq!(
                wrap("\x1b[31ma\x1b[0m\u{ad}界", &options),
                vec!["\x1b[31ma\x1b[0m-", "界"]
            );
            assert_eq!(
                wrap("a\u{ad}\x1b[32m界\x1b[0m", options),
                vec!["a-", "\x1b[32m界\x1b[0m"]
            );
        }
        assert_eq!(
            wrap("\x1b[31ma-\x1b[0m\u{ad}bc", 3),
            vec!["\x1b[31ma-\x1b[0m", "bc"]
        );
    }

    #[test]
    fn soft_hyphens_keep_color_resets_before_indent() {
        let options = Options::new(3).subsequent_indent(">");
        assert_eq!(
            wrap("\x1b[31mab\u{ad}\x1b[0mcd", &options),
            vec!["\x1b[31mab-\x1b[0m", ">cd"]
        );
        assert_eq!(
            wrap("\x1b[31mab\u{ad}\x1b[39;49mcd", options),
            vec!["\x1b[31mab-\x1b[39;49m", ">cd"]
        );
    }

    #[test]
    fn soft_hyphens_inside_ansi_sequences() {
        let text = "\x1b]0;one-two\u{ad} three\x07ab\u{ad}cd";
        assert_eq!(
            wrap(text, 3),
            vec!["\x1b]0;one-two\u{ad} three\x07ab-", "cd"]
        );
        let options = Options::new(3)
            .word_separator(WordSeparator::AsciiSpace)
            .word_splitter(WordSplitter::NoHyphenation);
        assert_eq!(
            wrap("\x1b]0;one-two three\x07ab\u{ad}cd", options),
            vec!["\x1b]0;one-two three\x07abc", "d"]
        );
    }

    #[test]
    fn soft_hyphens_disabled_preserve_ansi_positions() {
        let options = Options::new(2)
            .word_separator(WordSeparator::AsciiSpace)
            .word_splitter(WordSplitter::NoHyphenation)
            .wrap_algorithm(WrapAlgorithm::FirstFit)
            .subsequent_indent(">");
        assert_eq!(
            wrap("\x1b[31ma\u{ad}b\x1b[39;49mc", &options),
            wrap("\x1b[31mab\x1b[39;49mc", options)
        );
    }

    #[test]
    fn soft_hyphens_in_titles_keep_indentation() {
        let options = Options::new(10)
            .word_separator(WordSeparator::AsciiSpace)
            .subsequent_indent(">");
        assert_eq!(
            wrap("x\n\x1b]0;t\u{ad}\x07", options),
            vec!["x", ">\x1b]0;t\u{ad}\x07"]
        );
    }

    #[test]
    #[cfg(feature = "unicode-width")]
    fn soft_hyphens_before_combining_marks() {
        let options = Options::new(1)
            .word_separator(WordSeparator::AsciiSpace)
            .wrap_algorithm(WrapAlgorithm::FirstFit);
        assert_eq!(wrap("a\u{ad}\u{301}b", options), vec!["a\u{301}", "b"]);
    }

    #[test]
    fn soft_hyphens_next_to_custom_splits() {
        let splitter =
            WordSplitter::Custom(|word| word.match_indices('_').map(|(idx, _)| idx + 1).collect());
        let options = Options::new(80).word_splitter(splitter.clone());
        assert_eq!(wrap("a_\u{ad} b", options), vec!["a_ b"]);
        let options = Options::new(3).word_splitter(splitter);
        assert_eq!(wrap("a_\u{ad} b", options), vec!["a_", "b"]);
    }

    #[test]
    fn trailing_hyphen() {
        let options = Options::new(5).break_words(false);
        assert_eq!(wrap("foobar-", &options), vec!["foobar-"]);
    }

    #[test]
    fn multiple_hyphens() {
        assert_eq!(wrap("foo-bar-baz", 5), vec!["foo-", "bar-", "baz"]);
    }

    #[test]
    fn hyphens_flag() {
        let options = Options::new(5).break_words(false);
        assert_eq!(
            wrap("The --foo-bar flag.", &options),
            vec!["The", "--foo-", "bar", "flag."]
        );
    }

    #[test]
    fn repeated_hyphens() {
        let options = Options::new(4).break_words(false);
        assert_eq!(wrap("foo--bar", &options), vec!["foo--bar"]);
    }

    #[test]
    fn hyphens_alphanumeric() {
        assert_eq!(wrap("Na2-CH4", 5), vec!["Na2-", "CH4"]);
    }

    #[test]
    fn hyphens_non_alphanumeric() {
        let options = Options::new(5).break_words(false);
        assert_eq!(wrap("foo(-)bar", &options), vec!["foo(-)bar"]);
    }

    #[test]
    fn multiple_splits() {
        assert_eq!(wrap("foo-bar-baz", 9), vec!["foo-bar-", "baz"]);
    }

    #[test]
    fn forced_split() {
        let options = Options::new(5).break_words(false);
        assert_eq!(wrap("foobar-baz", &options), vec!["foobar-", "baz"]);
    }

    #[test]
    fn multiple_unbroken_words_issue_193() {
        let options = Options::new(3).break_words(false);
        assert_eq!(
            wrap("small large tiny", &options),
            vec!["small", "large", "tiny"]
        );
        assert_eq!(
            wrap("small  large   tiny", &options),
            vec!["small", "large", "tiny"]
        );
    }

    #[test]
    fn very_narrow_lines_issue_193() {
        let options = Options::new(1).break_words(false);
        assert_eq!(wrap("fooo x y", &options), vec!["fooo", "x", "y"]);
        assert_eq!(wrap("fooo   x     y", &options), vec!["fooo", "x", "y"]);
    }

    #[test]
    fn simple_hyphens() {
        let options = Options::new(8).word_splitter(WordSplitter::HyphenSplitter);
        assert_eq!(wrap("foo bar-baz", &options), vec!["foo bar-", "baz"]);
    }

    #[test]
    fn no_hyphenation() {
        let options = Options::new(8).word_splitter(WordSplitter::NoHyphenation);
        assert_eq!(wrap("foo bar-baz", &options), vec!["foo", "bar-baz"]);
    }

    #[test]
    #[cfg(feature = "hyphenation")]
    fn auto_hyphenation_double_hyphenation() {
        let dictionary = Standard::from_embedded(Language::EnglishUS).unwrap();
        let options = Options::new(10);
        assert_eq!(
            wrap("Internationalization", &options),
            vec!["Internatio", "nalization"]
        );

        let options = Options::new(10).word_splitter(WordSplitter::Hyphenation(dictionary));
        assert_eq!(
            wrap("Internationalization", &options),
            vec!["Interna-", "tionaliza-", "tion"]
        );
    }

    #[test]
    #[cfg(feature = "hyphenation")]
    fn auto_hyphenation_issue_158() {
        let dictionary = Standard::from_embedded(Language::EnglishUS).unwrap();
        let options = Options::new(10);
        assert_eq!(
            wrap("participation is the key to success", &options),
            vec!["participat", "ion is", "the key to", "success"]
        );

        let options = Options::new(10).word_splitter(WordSplitter::Hyphenation(dictionary));
        assert_eq!(
            wrap("participation is the key to success", &options),
            vec!["partici-", "pation is", "the key to", "success"]
        );
    }

    #[test]
    #[cfg(feature = "hyphenation")]
    fn split_len_hyphenation() {
        // Test that hyphenation takes the width of the whitespace
        // into account.
        let dictionary = Standard::from_embedded(Language::EnglishUS).unwrap();
        let options = Options::new(15).word_splitter(WordSplitter::Hyphenation(dictionary));
        assert_eq!(
            wrap("garbage   collection", &options),
            vec!["garbage   col-", "lection"]
        );
    }

    #[test]
    #[cfg(feature = "hyphenation")]
    fn borrowed_lines() {
        // Lines that end with an extra hyphen are owned, the final
        // line is borrowed.
        use alloc::borrow::Cow::{Borrowed, Owned};
        let dictionary = Standard::from_embedded(Language::EnglishUS).unwrap();
        let options = Options::new(10).word_splitter(WordSplitter::Hyphenation(dictionary));
        let lines = wrap("Internationalization", &options);
        assert_eq!(lines, vec!["Interna-", "tionaliza-", "tion"]);
        if let Borrowed(s) = lines[0] {
            assert!(false, "should not have been borrowed: {:?}", s);
        }
        if let Borrowed(s) = lines[1] {
            assert!(false, "should not have been borrowed: {:?}", s);
        }
        if let Owned(ref s) = lines[2] {
            assert!(false, "should not have been owned: {:?}", s);
        }
    }

    #[test]
    #[cfg(feature = "hyphenation")]
    fn auto_hyphenation_with_hyphen() {
        let dictionary = Standard::from_embedded(Language::EnglishUS).unwrap();
        let options = Options::new(8).break_words(false);
        assert_eq!(
            wrap("over-caffinated", &options),
            vec!["over-", "caffinated"]
        );

        let options = options.word_splitter(WordSplitter::Hyphenation(dictionary));
        assert_eq!(
            wrap("over-caffinated", &options),
            vec!["over-", "caffi-", "nated"]
        );
    }

    #[test]
    fn break_words() {
        assert_eq!(wrap("foobarbaz", 3), vec!["foo", "bar", "baz"]);
    }

    #[test]
    fn break_words_wide_characters() {
        // Even the poor man's version of `ch_width` counts these
        // characters as wide.
        let options = Options::new(5).word_separator(WordSeparator::AsciiSpace);
        assert_eq!(wrap("Ｈｅｌｌｏ", options), vec!["Ｈｅ", "ｌｌ", "ｏ"]);
    }

    #[test]
    fn break_words_zero_width() {
        assert_eq!(wrap("foobar", 0), vec!["f", "o", "o", "b", "a", "r"]);
    }

    #[test]
    fn break_long_first_word() {
        assert_eq!(wrap("testx y", 4), vec!["test", "x y"]);
    }

    #[test]
    fn wrap_preserves_line_breaks_trims_whitespace() {
        assert_eq!(wrap("  ", 80), vec![""]);
        assert_eq!(wrap("  \n  ", 80), vec!["", ""]);
        assert_eq!(wrap("  \n \n  \n ", 80), vec!["", "", "", ""]);
    }

    #[test]
    fn wrap_preserves_line_breaks_and_trailing_whitespace() {
        let options = Options::new(80).preserve_trailing_space(true);
        assert_eq!(wrap("  ", &options), vec!["  "]);
        assert_eq!(wrap("  \n  ", &options), vec!["  ", "  "]);
        assert_eq!(wrap("  \n \n  \n ", &options), vec!["  ", " ", "  ", " "]);
    }

    #[test]
    fn preserve_trailing_space_borrows_spaces() {
        use alloc::borrow::Cow::Owned;
        let lines = wrap(
            "foo bar baz",
            Options::new(10).preserve_trailing_space(true),
        );
        assert_eq!(lines, vec!["foo bar ", "baz"]);
        if let Owned(ref s) = lines[0] {
            assert!(false, "should not have been owned: {:?}", s);
        }
    }

    #[test]
    fn wrap_colored_text() {
        // The words are much longer than 6 bytes, but they remain
        // intact after filling the text.
        let green_hello = "\u{1b}[0m\u{1b}[32mHello\u{1b}[0m";
        let blue_world = "\u{1b}[0m\u{1b}[34mWorld!\u{1b}[0m";
        assert_eq!(
            wrap(&format!("{} {}", green_hello, blue_world), 6),
            vec![green_hello, blue_world],
        );
    }
}
