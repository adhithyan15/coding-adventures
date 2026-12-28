//! The parser-facing context constructors: each accepts only the states it can
//! resume, and only a bare data context counts as the data state.

use coding_adventures_html_lexer::{
    DoctypeSeed, HtmlLexContext, HtmlTokenizerState as State, StartTagSeed,
};

#[test]
fn only_a_bare_data_context_is_data() {
    let bare = HtmlLexContext::data;
    assert!(bare().is_data());
    for context in [
        HtmlLexContext::new(State::Rcdata),
        bare().with_last_start_tag("title"),
        bare().with_current_start_tag(StartTagSeed::new("a")),
        bare().with_current_end_tag("a"),
        bare().with_current_comment("c"),
        bare().with_current_doctype(DoctypeSeed::new()),
        bare().with_temporary_buffer("t"),
        bare().with_return_state(State::Data),
    ] {
        assert!(!context.is_data(), "{context:?}");
    }
}

#[test]
fn continuation_constructors_refuse_states_they_cannot_resume() {
    assert!(HtmlLexContext::comment_continuation(State::CommentEnd, "c").is_some());
    assert!(HtmlLexContext::comment_continuation(State::Data, "c").is_none());

    assert!(
        HtmlLexContext::end_tag_continuation(State::RcdataEndTagName, "title", "ti", "ti")
            .is_some()
    );
    assert!(HtmlLexContext::end_tag_continuation(State::Data, "title", "ti", "ti").is_none());

    let reference = State::TextNamedCharacterReference;
    assert!(
        HtmlLexContext::character_reference_continuation(reference, State::Data, "&a").is_some()
    );
    assert!(
        HtmlLexContext::character_reference_continuation(reference, State::TagName, "&a").is_none()
    );
    assert!(
        HtmlLexContext::character_reference_continuation(State::Data, State::Data, "&a").is_none()
    );
}
