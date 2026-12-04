//! String choices (`'linear' | 'radial' | ...`) as Rust enums that never lose a word they don't know.
//!
//! A file from a newer Frameling may hold a choice this build has never heard of. It stays as `Other("...")` and is
//! written back exactly, so opening and saving in an older build doesn't quietly change the drawing.

/// `str_enum! { pub enum GradientKind { Linear = "linear", Radial = "radial" } }`
#[macro_export]
macro_rules! str_enum {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        $vis enum $name {
            $($(#[$vmeta])* $variant,)+
            /// A word from a newer Frameling, kept as written.
            Other(String),
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $text,)+
                    Self::Other(s) => s.as_str(),
                }
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = ::std::convert::Infallible;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ok(match s {
                    $($text => Self::$variant,)+
                    other => Self::Other(other.to_owned()),
                })
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <::std::borrow::Cow<'de, str> as ::serde::Deserialize>::deserialize(d)?;
                Ok(s.parse().unwrap())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    crate::str_enum! { enum Kind { Linear = "linear", Radial = "radial" } }

    #[test]
    fn known_and_unknown_words_round_trip() {
        let k: Vec<Kind> = serde_json::from_str(r#"["linear","radial","spiral"]"#).unwrap();
        assert_eq!(k, vec![Kind::Linear, Kind::Radial, Kind::Other("spiral".into())]);
        assert_eq!(serde_json::to_string(&k).unwrap(), r#"["linear","radial","spiral"]"#);
    }
}
