# OSCQuery source fixtures

Trees and `HOST_INFO` replies that the OSCQuery reader (`crates/qtable-engine/src/oscquery`) must
read. Each `<case>.json` holds the `tree` an OSCQuery server returns for a node request and the
`host_info` it returns for `?HOST_INFO`, taken on 2026-12-07 from the paired cases of the import
mapping rules (accepted 2026-12-06), whose own files also carry the expected import result.
`spec-examples.json` holds the examples of the OSCQuery proposal (Vidvox/OSCQueryProposal, commit
`e3d8e3b9`, README): three complete trees, three fragments without `FULL_PATH`, the replies to
attribute queries, and the `HOST_INFO` example.

The tests in `crates/qtable-engine/tests/oscquery_fixtures.rs` read every file here, so a new
`<case>.json` is picked up without a code change.

`mapping/<case>.json` holds each case's HTTP `context`, any `category_overrides`, and the
`expected` import result (the Target definition, skipped forms, notices and proposed Output),
copied unchanged on 2026-12-08 from the same paired cases. The tests in
`crates/qtable-engine/tests/oscquery_map_fixtures.rs` map every case and compare. Where the
mapping follows the accepted rules over a case, that test's `adjust` changes the expectation, with the
reason, in one place.

`import/<case>.json` holds receivers written for the import's commit tests
(`crates/qtable-engine/tests/oscquery_import.rs`), in the same `tree` and `host_info` form.
`bopos-like.json` is a fleet of three targets (`/strings`, `/brass`, `/all`) with one shape
under each, the case "Use as template" serves. `bopos-trig-names.json` is bopOS's `/all/trig` reply and
`HOST_INFO` as it served them on 2026-12-09, with `ARGUMENT_NAMES` added to each method and
overload (and advertised in `EXTENSIONS`) as drafted for the OSCQuery proposal that day, using the names its
`DESCRIPTION`s gave. `bopos-all.json` is bopOS's `/all` reply and `HOST_INFO` (asked at `/all`) as it
served them on 2026-12-09, unchanged: 15 methods, 7 of them with 4 overloads each, and no
`ARGUMENT_NAMES`. The tests that read every `<case>.json` here skip subdirectories.
`import/bopos-all-nodes.json` is the shape of bopOS's `/all` as read from its live tree on 2026-12-09: 15 methods (8 events, 7 parameters) in four nodes (`trig`, `tilt`, `bg`, `point`). The Target face's grouping captures import it.
