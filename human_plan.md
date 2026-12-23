This project is for SyllaRhyme, a Rust based notepad editor that is designed to help users more easily create rhymes (for songs and poems).

The premise behind it is simple: I want to create a "simple" note editor that can track the syllables of words (and easily display them below each word) and easily help a user find rhyming words or phrases to a selected word or phrase.

For the style of the note editor, I'm looking for something similar to Omawrite (https://github.com/omacom/omawrite) where it's a largely empty or undisturbed notepad editor (compared to something like Notepad++ or Kate). The main differences between this editor and Omawrite are as follows:
* We want to track syllables for words and/or lines (option to select one, or both). Displaying the syllables can be done in a few different ways
  * For word syllables, it can be a small number display below each word, or a trigger action where hovering over a word shows the syllables for that word.
  * For lines syllables, they can be displayed like line numbers (with a sectioned of area of the editor, designated for line numbers except it's the syllable count for the line rather than the actual line number)
* We want to track rhymes between lines
  * Most rhyming software is focused on the end rhyme, but I'm also focused on words that rhyme within the lines (not just the last words). We would need to come up with a rhyming scheme (either color coding, or underline styling/coloring) to indiciate when words rhyme with eachother between lines.
* There should be an easy rhyme suggestion button/trigger/feature that suggests rhymes to either a word, or phrase based on what the user is looking for
  * If going with a phrase based approach, would have to rely on the user selecting a phrase to try and rhyme for. I think for the time being, we should just try focusing on individual word rhyming (and if that works well, we can shift to phrase rhyming)
  * At this time, I think either a right-click option (to suggest rhymes) or a CTRL+Space trigger (almost like an intellisense feature). Will need some sort of popup window displaying options (sorted from best to worst rhymes), that the user can easily cancel from
  
In terms of the rhyming/dictionary system, I had initially imagined an offline system/catalog/index that we could refer back to -- is that a plausible idea without making our Rust binary file too large?

All in all, for an end goal I'd like a note editor where the following rhyme:

```
Blood dripping on my face
I got one man down
Now slipping on my pace
I see the light inbound
```

Would mean that dripping/sipping rhyme, face/pace rhyme, down/inbound rhyme, are all indicated as rhyming, and if the user wanted they could get different suggestions to match the down rhyme in place of inbound. Though now that I think about the text above, if the user is on the word "inbound" but hasn't yet typed it out, hitting CTRL+Space should (in theory) trigger to suggest rhymes for the word "down". However, because there's so much variability in how rhymes work (and what rhymes between lines), rather than trying to auto detect/determine which word to rhyme against, we need to come up with a way so a user can "select" or "choose" a word to rhyme against without losing their cursor/caret position. So that way if the user has "I see the light " typed out, they should (somehow) be able to trigger a rhyme suggestion against the word down (such as a right click or hover action) without moving the caret from the position "light ".
