# needs-toolchain: python
bundle config set path vendor/bundle
bundle install --quiet
bundle exec standardrb --no-fix lib/ test/ exe/
bundle exec rake test
ruby -Ilib exe/self_corpus_runner
python3 ../../../scripts/warrant_negctl.py -- ruby -Ilib exe/self_corpus_runner --sabotage always-pass
