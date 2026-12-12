# needs-toolchain: python
cpanm --installdeps --quiet .
prove -Ilib -v t/
perl -Ilib bin/self_corpus_runner.pl
python3 ../../../scripts/warrant_negctl.py -- perl -Ilib bin/self_corpus_runner.pl --sabotage always-pass
