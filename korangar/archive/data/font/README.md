# Fonts

Korangar uses a primary font plus any number of fallback fonts. If the primary font does not contain a glyph, the
fallback fonts are tried in order. Multiple fallback fonts are supported.

## Bundled fonts

- `NotoSans.ttf`: Noto Sans (Latin, Cyrillic, Greek). Licensed under the SIL Open Font License, see `OFL.txt`.
- `NotoSansKR.ttf`: Noto Sans CJK KR, subset to the Hangul syllables, Hanja, kana, punctuation and symbols used by the
  Korean game data, plus all Hangul syllables so arbitrary Korean text (names, chat, dialogs) can be displayed. Licensed
  under the SIL Open Font License, see `OFL-NotoSansCJK.txt`.

The Korean fallback is required for servers whose `data.grf` uses Korean text for skill and item names. Without it those
characters are rendered as empty rectangles ("tofu").

## Using a different font

1. Copy the font file into the `archive/data/font` folder.
2. Add the name of the font file without the `.ttf` extension to the font list passed to `FontLoader::new` in the
   `korangar/src/lib.rs` file. The first entry is used as the primary font, the remaining entries are fallbacks.
