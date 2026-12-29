use super::*;

fn option(value: OscArgument) -> EnumOption {
    EnumOption {
        label: String::new(),
        value,
    }
}

fn conversion(value_type: FieldType, control: Control, options: usize) -> Conversion {
    Conversion {
        value_type,
        control,
        option_count: options,
        alpha: true,
    }
}

#[test]
fn wire_decides_each_type_once() {
    let float = conversion(FieldType::Float, Control::Slider, 0);
    assert_eq!(float.wire(0.25), Some(Wire::Float(0.25)));
    let int = conversion(FieldType::Int, Control::NumberBox, 0);
    assert_eq!(int.wire(-1.6), Some(Wire::Int(-2)));
    assert_eq!(int.wire(2.5), Some(Wire::Int(3)));
    let bool = conversion(FieldType::Bool, Control::Toggle, 0);
    assert_eq!(bool.wire(0.0), Some(Wire::Bool(false)));
    assert_eq!(bool.wire(1.0), Some(Wire::Bool(true)));
    // A String field holds no number.
    assert_eq!(
        conversion(FieldType::String, Control::Text, 0).wire(1.0),
        None
    );
}

#[test]
fn an_enum_index_past_its_options_selects_nothing() {
    let options = [
        option(OscArgument::String("a".into())),
        option(OscArgument::String("b".into())),
    ];
    let enum_ = conversion(FieldType::String, Control::Enum, options.len());
    assert_eq!(enum_.wire(0.0), Some(Wire::Option(0)));
    assert_eq!(enum_.wire(0.6), Some(Wire::Option(1)));
    assert_eq!(enum_.wire(2.0), None);
    assert_eq!(enum_.wire(1e9), None);
    // The same answer for every client that builds an argument.
    assert_eq!(
        enum_.argument(&options, 1.0),
        Some(OscArgument::String("b".into()))
    );
    assert_eq!(enum_.argument(&options, 2.0), None);
    assert_eq!(enum_.argument(&[], 0.0), None);
}

#[test]
fn a_field_falls_back_to_its_default_where_the_value_selects_nothing() {
    let field = FieldDef::new(FieldKey("mode".into()), FieldType::String, true);
    assert_eq!(field.options.len(), 2);
    let default = field.default.clone();
    assert_eq!(field.argument_at(1.0), field.options[1].value);
    assert_eq!(field.argument_at(7.0), default);
    assert_eq!(
        field.current_argument(Some(&CurrentValue::Number(7.0))),
        default
    );
    assert_eq!(
        field.current_argument(Some(&CurrentValue::Number(1.0))),
        field.options[1].value
    );
}
