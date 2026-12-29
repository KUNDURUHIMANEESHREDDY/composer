import pathlib
p = pathlib.Path('crates/orchestration/src/discovery_query_recovery.rs')
lines = p.read_text().split('\n')
new_lines = [
    '    let mut subject = input.to_ascii_lowercase();',
    '    # Collect meaningful terms from between the operation verb and "to"/"into".',
    '    # These are usually more specific than the singular input field name alone.',
    '    let mid_terms: Vec<&str> = if let Some(vp) = words.iter().position(|w| w == "convert") {',
    '        words[vp + 1..boundary]',
    '            .iter()',
    '            .filter(|w| !matches!(w.as_str(), "a" | "an" | "the"))',
    '            .filter(|w| !w.eq_ignore_ascii_case(input) && !w.eq_ignore_ascii_case(output))',
    '            .collect()',
    '    } else {',
    '        Vec::new()',
    '    };',
    '    let is_generic_output = matches!(',
    '        output.to_ascii_lowercase().as_str(),',
    '        "result" | "output" | "value" | "text" | "string"',
    '    );',
    '    let mut subject = input.to_ascii_lowercase();',
    '    # A bounded alternative to literal singular field names in descriptions.',
    '    if !subject.ends_with(\'s\') {',
    '        subject.push(\'s\');',
    '    }',
    '    let query = if !mid_terms.is_empty() && is_generic_output {',
    '        format!("{} {}", mid_terms.join(" "), context)',
    '    } else {',
    '        format!("{} {} {}", subject, output.to_ascii_lowercase(), context)',
    '    };',
    '    (query.len() <= 64).then_some(query)',
]
new_content = '\n'.join(lines[:653] + new_lines + lines[660:])
p.write_text(new_content)
print('REPLACED')
