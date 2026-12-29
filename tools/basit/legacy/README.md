# The app's old label list

`labels.app.json` is the list the app's assistant shipped with: **19 labels**, and it has no
`__ask__` class at all. A model trained on it can never say «اسأل» — every sentence comes back as
an action, `acted` is 100 % and `false_ask` is 0, and those perfect numbers mean nothing.

**The one source now is [`../labels_corpus.json`](../labels_corpus.json): 34 labels, `__ask__`
among them.** `train.py` defaults to it, and `prep_intents.py` refuses a list without `__ask__`.

The two lists are not a rename of each other: 22 labels are in the corpus alone, and 7 are here
alone (`batch_rename`, `organize_by_category`, `organize_by_date`, `stage_to_shelf`, `list`,
`sort_filter`, `show_size`) — each of those is an alias of a corpus label. Nothing reads this file
any more; it is kept so the difference can be read, not used.
