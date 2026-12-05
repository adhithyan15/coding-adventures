/*
 * self_corpus_runner.c -- Standalone CLI runner for test-bootstrap-v1/cases.tfv (TF01 §4, §6).
 *
 * Usage:
 *   self_corpus_runner [--seed <u64>] [--sabotage always-pass] [--nocapture]
 */
#include "test_bootstrap.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char *read_file_all(const char *path, size_t *out_len)
{
    FILE *f = fopen(path, "rb");
    long size;
    char *buf;
    size_t got;
    if (f == NULL) {
        return NULL;
    }
    if (fseek(f, 0, SEEK_END) != 0 || (size = ftell(f)) < 0 || fseek(f, 0, SEEK_SET) != 0) {
        (void)fclose(f);
        return NULL;
    }
    buf = (char *)malloc((size_t)size + 1);
    if (buf == NULL) {
        (void)fclose(f);
        return NULL;
    }
    got = fread(buf, 1, (size_t)size, f);
    (void)fclose(f);
    buf[got] = '\0';
    if (out_len != NULL) {
        *out_len = got;
    }
    return buf;
}

static char *load_corpus_tfv(size_t *out_len)
{
    static const char *const candidates[] = {
        "../../../specs/fixtures/test-bootstrap-v1/cases.tfv",
        "code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../../../code/specs/fixtures/test-bootstrap-v1/cases.tfv",
        "../../../../specs/fixtures/test-bootstrap-v1/cases.tfv"
    };
    size_t i;
    for (i = 0; i < sizeof candidates / sizeof candidates[0]; i++) {
        char *buf = read_file_all(candidates[i], out_len);
        if (buf != NULL) {
            return buf;
        }
    }
    return NULL;
}

int main(int argc, char **argv)
{
    size_t len = 0;
    char *text;
    tf_doc_t doc;
    tf_suite_t suite;
    char err[256];
    int rc;

    text = load_corpus_tfv(&len);
    if (text == NULL) {
        (void)fprintf(stderr, "self_corpus_runner: could not locate test-bootstrap-v1/cases.tfv\n");
        return 1;
    }

    if (tf_tfv_parse(text, len, &doc, err, sizeof err) != 0) {
        (void)fprintf(stderr, "self_corpus_runner: parse error: %s\n", err);
        free(text);
        return 1;
    }
    free(text);

    tf_suite_init(&suite);
    if (tf_build_self_corpus_suite(&doc, &suite) != 0) {
        (void)fprintf(stderr, "self_corpus_runner: failed to build suite\n");
        tf_suite_free(&suite);
        tf_doc_free(&doc);
        return 1;
    }

    rc = tf_run_main(&suite, argc, (const char *const *)argv, stdout, stderr);
    tf_suite_free(&suite);
    tf_doc_free(&doc);
    return rc;
}
