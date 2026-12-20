# parity/corpora/upstream/

Held-out test sets copied unchanged from
[datamade/usaddress](https://github.com/datamade/usaddress) tag `v0.5.16`, commit
`aa7699b53a0843fc443f9e87285b88cbd9eaf50a`, path `measure_performance/test_data/`:
`labeled.xml`, `multi_word_state_addresses.xml`, `simple_address_patterns.xml`,
`synthetic_clean_osm_data.xml`, `synthetic_osm_data.xml`, `us50_test_tagged.xml`.

They are parity corpora (inputs for goldens and for model comparison), not training
data. usaddress is MIT licensed. `us50_test_tagged.xml` is the IITB / Sunita Sarawagi
us50 test set (NCSA license, see `../../../THIRD_PARTY_LICENSES.md`); the `synthetic_*`
files are derived from OpenStreetMap (ODbL), see `../../../models/MODELS.md`.

This directory is not part of the published crate.
