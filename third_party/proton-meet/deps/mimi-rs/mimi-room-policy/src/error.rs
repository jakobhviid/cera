// Copyright 2025 Nexun Foundation
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

#[derive(Debug, thiserror::Error)]
pub enum MimiPolicyError {
    #[error(transparent)]
    SpecError(#[from] mls_spec::MlsSpecError),
    #[error(transparent)]
    HistoryPolicyError(#[from] crate::spec::history::HistoryPolicyError),
    #[error(transparent)]
    AuthorizerError(#[from] crate::authorizer::AuthorizerError),
    #[error("Invalid UTF-8 String: {0}")]
    InvalidUTF8(#[from] std::string::FromUtf8Error),
}

pub type MimiPolicyResult<T> = Result<T, MimiPolicyError>;
