# 0003 Coalesce local edits by content

Accepted 2026-12-12

Editors can save a file several times while a check runs. A timestamp alone
cannot describe untracked inputs, renames or changes to executable bits.

Poll Git and hash the dirty inputs. Start after two matching observations,
then compare again at exit. If the inputs changed, label the check superseded
and schedule the latest state. Run only one foreground check at a time.

This avoids copying the checkout on every save. A transient edit reverted
before completion may be invisible. Restart on ignored dependency or
environment changes. A watch result is local feedback.
