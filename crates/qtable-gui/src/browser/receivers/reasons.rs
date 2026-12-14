//! The mapping's codes in words, for the report beside the namespace. Each match is exhaustive,
//! so a code the engine adds stops the build until it has a sentence here.
use qtable_engine::oscquery::{Notice, NoticeCode, SkipReason};

/// Why a form made no entry, in a short phrase.
pub(super) fn skip(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::PathMismatch => "its FULL_PATH disagrees with where the tree puts it",
        SkipReason::MissingFullPath => "a method without a FULL_PATH",
        SkipReason::InvalidPath => "not an OSC address qtable can send to",
        SkipReason::DuplicatePath => "a second method at an address already described",
        SkipReason::OverloadContents => "an overload with CONTENTS",
        SkipReason::NestedOverloads => "an overload with OVERLOADS of its own",
        SkipReason::OverloadPathMismatch => "an overload at another address than its owner's",
        SkipReason::DuplicateForm => "a second form with the same TYPE at this address",
        SkipReason::MissingType => "no TYPE, and qtable does not guess one",
        SkipReason::InvalidType => "a TYPE that is not a string",
        SkipReason::InvalidAccess => "an ACCESS that is not 0, 1, 2 or 3",
        SkipReason::NoValueAccess => "ACCESS 0: nothing to send",
        SkipReason::ReadOnly => "ACCESS 1: the value can be read, not set",
        SkipReason::UnsupportedArray => "arrays in TYPE are not supported",
        SkipReason::UnsupportedType => "a type tag qtable cannot send as written",
        SkipReason::UnsupportedConstantSlots => "I or N beside other tags",
        SkipReason::ArityLimit => "more than 16 arguments",
        SkipReason::StringParameterNeedsOptions => "a String parameter needs VALS to choose from",
        SkipReason::BoolDomainUnsupported => "a Bool limited to one value",
        SkipReason::StringBoundsUnsupported => "String MIN or MAX without VALS",
        SkipReason::AttributeShape => "an attribute of the wrong shape",
        SkipReason::InvalidBounds => "MIN or MAX the type cannot hold",
        SkipReason::InvalidVals => "VALS the type cannot hold",
        SkipReason::InconsistentDomain => "VALS outside MIN and MAX",
        SkipReason::EmptyVals => "VALS with nothing in it",
        SkipReason::EnumLimit => "more than 64 distinct VALS",
        SkipReason::OptionRoundingCollision => "VALS that round to one 32-bit float",
        SkipReason::TriggerCannotBeParameter => "a trigger holds no value",
        SkipReason::ParameterConflict => "another form is already the parameter here",
    }
}

/// What a notice says, with its particulars after a colon where the mapping gave any.
pub(super) fn notice(notice: &Notice) -> String {
    let base = match notice.code {
        NoticeCode::CategoryLowConfidence => {
            "no VALUE it could hold, so taking it as an event is a guess"
        }
        NoticeCode::WriteOnlyValue => "ACCESS 2 with a VALUE: read data on a write-only form",
        NoticeCode::SynthesizedBounds => "no MIN or MAX: the type's own limits stand in",
        NoticeCode::DuplicateValsRemoved => "repeated VALS kept once",
        NoticeCode::ValueSeedReplaced => "its VALUE is not legal here: starts at qtable's default",
        NoticeCode::AttributeShape => "a hint of the wrong shape was ignored",
        NoticeCode::ArgumentNamesShape => {
            "ARGUMENT_NAMES of the wrong shape was ignored: its arguments keep qtable's names"
        }
        NoticeCode::CriticalTransport => "asks for reliable delivery, which UDP cannot give",
        NoticeCode::ParameterOverloadSelected => "the parameter is an overload of this address",
        NoticeCode::AlternateValueFormRetained => {
            "other value forms here are kept in the snapshot only"
        }
        NoticeCode::TcpUnsupported => "the receiver asks for TCP, which qtable does not send",
        NoticeCode::InvalidDestination => "the receiver names a destination qtable cannot send to",
        NoticeCode::HostInfoUnavailable => "no HOST_INFO answer, so no destination",
        NoticeCode::ExtensionsNotAdvertised => "uses attributes its EXTENSIONS do not advertise",
        NoticeCode::OverrideUnmatched => "a category choice that names no form of the tree",
        NoticeCode::FormUnmatched => "a ticked form that names no form of the tree",
    };
    if notice.detail.is_empty() {
        base.to_owned()
    } else {
        format!("{base}: {}", notice.detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_reads_as_words_with_no_code_in_it() {
        for reason in [
            SkipReason::PathMismatch,
            SkipReason::ReadOnly,
            SkipReason::UnsupportedType,
            SkipReason::ParameterConflict,
        ] {
            let text = skip(reason);
            assert!(!text.is_empty() && !text.contains(reason.code()), "{text}");
        }
    }

    #[test]
    fn a_notice_keeps_its_particulars() {
        let notice = notice(&Notice {
            path: "/a".into(),
            form: None,
            code: NoticeCode::InvalidDestination,
            detail: "port 70000".into(),
        });
        assert!(notice.ends_with(": port 70000"), "{notice}");
    }
}
