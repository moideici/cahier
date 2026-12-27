//! Le document vierge et les modèles de « Fichier > Nouveau ».

use cahier_core::{format, template};

#[test]
fn a_blank_document_has_no_header_nor_footer() {
    for section in &template::blank().sections {
        assert!(section.header.is_none() && section.footer.is_none());
    }
}

#[test]
fn every_template_is_built_and_reads_back() {
    for t in template::TEMPLATES {
        let doc = template::create(t.id).unwrap_or_else(|| panic!("{}", t.id));
        let again = format::read(&format::write(&doc).unwrap()).unwrap();
        assert_eq!(again.sections, doc.sections, "{}", t.id);
        let footer = doc.sections[0].footer.is_some();
        assert_eq!(footer, t.id != "blank", "{}", t.id);
    }
    assert!(template::create("inconnu").is_none());
}
