//! The requests Cera builds itself, beside the SDK's own (ARCHITECTURE.md, "Using the SDK"). `muon` splits a path into
//! segments and encodes each, so a query written into the path (`/contacts/v4/contacts?PageSize=1`) reaches Proton as
//! part of the last segment and is refused (2061, checked 2026-12-25). Parameters go through [`get`].

use mail_muon::http::{HttpReq, Method};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}: parameters go in the query, not the path")]
pub struct QueryInPath(pub String);

/// A `GET` of `path` with its parameters as a query.
pub fn get(path: &str, query: &[(&str, &str)]) -> Result<HttpReq, QueryInPath> {
    if path.contains(['?', '#', '&']) {
        return Err(QueryInPath(path.to_owned()));
    }
    Ok(query.iter().fold(HttpReq::new(Method::GET, path), |request, pair| request.query(*pair)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_become_a_query() {
        let request = get("/contacts/v4/contacts", &[("PageSize", "1")]).unwrap();
        assert_eq!(request.get_path(), ["contacts", "v4", "contacts"]);
        assert_eq!(request.get_query(), [("PageSize".to_owned(), Some("1".to_owned()))]);
    }

    #[test]
    fn a_query_in_the_path_is_refused() {
        for path in ["/contacts/v4/contacts?PageSize=1", "/a#b", "/a&b=1"] {
            assert_eq!(get(path, &[]).unwrap_err(), QueryInPath(path.to_owned()));
        }
    }
}
