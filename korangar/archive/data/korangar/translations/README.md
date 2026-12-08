# English names

The game data of the server stores skill and item names in Korean. These files
map skill and item ids to English display names, which the client uses instead
of the Korean names.

- `skill_names.txt`: one `id<TAB>name` pair per line
- `item_names.txt`: one `id<TAB>name` pair per line

Lines starting with `#` and empty lines are ignored. Ids that are not listed
keep the name from the game data, so names of content that only exists on the
server can be added here by hand.

The names were generated from the rAthena Renewal databases (`skill_db.yml`
and `item_db_*.yml`, https://github.com/rathena/rathena). Some content of the
server uses ids that differ from rAthena or does not exist there. Those entries
were appended to the files by hand and are marked with a comment.

Names of skills used by NPCs and GMs are not translated because players do not
see them. Only display names are taken from here; the sprite names of items
always come from the game data.
