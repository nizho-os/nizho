// The messages below follow Google's protocol definitions, cut down to the fields this program
// reads or writes. The definitions they come from carry this notice:
//
// Copyright 2020 Google LLC (wire_format.proto: Copyright 2023 Google LLC)
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     https://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Sources: ukey.proto, securemessage.proto, securegcm.proto, device_to_device_messages.proto,
// offline_wire_formats.proto and wire_format.proto, as found in quickie-core at commit ebe60cb. Changes: written as
// prost structures by hand instead of generated; unused messages and fields left out (prost
// skips fields it does not know); "required" fields are optional here and checked where read;
// enumerations are plain numbers with the constants below.

//! Protocol messages. Field numbers are Google's. Nothing here prints its contents.

/// UKEY2, the key exchange.
pub mod ukey {
    pub const ALERT: i32 = 1;
    pub const CLIENT_INIT: i32 = 2;
    pub const SERVER_INIT: i32 = 3;
    pub const CLIENT_FINISH: i32 = 4;
    /// The only handshake cipher Quick Share uses: P-256 with SHA-512.
    pub const P256_SHA512: i32 = 100;

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct Message {
        #[prost(int32, optional, tag = "1")]
        pub message_type: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub message_data: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct CipherCommitment {
        #[prost(int32, optional, tag = "1")]
        pub handshake_cipher: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub commitment: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ClientInit {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub random: Option<Vec<u8>>,
        #[prost(message, repeated, tag = "3")]
        pub cipher_commitments: Vec<CipherCommitment>,
        #[prost(string, optional, tag = "4")]
        pub next_protocol: Option<String>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ServerInit {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub random: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "3")]
        pub handshake_cipher: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "4")]
        pub public_key: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ClientFinished {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub public_key: Option<Vec<u8>>,
    }
}

/// SecureMessage, the envelope of every encrypted frame, and the public key format.
pub mod secure {
    pub const HMAC_SHA256: i32 = 1;
    pub const AES_256_CBC: i32 = 2;
    pub const EC_P256: i32 = 1;
    /// `GcmMetadata.type` of every message in a session.
    pub const DEVICE_TO_DEVICE_MESSAGE: i32 = 13;

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct SecureMessage {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub header_and_body: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub signature: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct Header {
        #[prost(int32, optional, tag = "1")]
        pub signature_scheme: Option<i32>,
        #[prost(int32, optional, tag = "2")]
        pub encryption_scheme: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "5")]
        pub iv: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "6")]
        pub public_metadata: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct HeaderAndBody {
        #[prost(message, optional, tag = "1")]
        pub header: Option<Header>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub body: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct GcmMetadata {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(int32, optional, tag = "2")]
        pub version: Option<i32>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct DeviceToDeviceMessage {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub message: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "2")]
        pub sequence_number: Option<i32>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct EcP256PublicKey {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub x: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub y: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct GenericPublicKey {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub ec_p256_public_key: Option<EcP256PublicKey>,
    }
}

/// Quick Share's own messages, carried inside "bytes payloads".
pub mod sharing {
    pub const V1: i32 = 1;
    pub const INTRODUCTION: i32 = 1;
    pub const RESPONSE: i32 = 2;
    pub const PAIRED_KEY_ENCRYPTION: i32 = 3;
    pub const PAIRED_KEY_RESULT: i32 = 4;
    pub const CANCEL: i32 = 6;
    /// `PairedKeyResult.status`: "we have no certificate of yours".
    pub const UNABLE: i32 = 3;
    // ConnectionResponse.status
    pub const ACCEPT: i32 = 1;
    // 2 is "reject". Every value that is not listed here is taken as that.
    pub const NOT_ENOUGH_SPACE: i32 = 3;
    pub const UNSUPPORTED: i32 = 4;
    pub const TIMED_OUT: i32 = 5;
    // FileMetadata.type
    pub const UNKNOWN: i32 = 0;
    pub const IMAGE: i32 = 1;
    pub const VIDEO: i32 = 2;
    pub const ANDROID_APP: i32 = 3;
    pub const AUDIO: i32 = 4;

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct Frame {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub v1: Option<V1Frame>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct V1Frame {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub introduction: Option<Introduction>,
        #[prost(message, optional, tag = "3")]
        pub connection_response: Option<ConnectionResponse>,
        #[prost(message, optional, tag = "4")]
        pub paired_key_encryption: Option<PairedKeyEncryption>,
        #[prost(message, optional, tag = "5")]
        pub paired_key_result: Option<PairedKeyResult>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct FileMetadata {
        #[prost(string, optional, tag = "1")]
        pub name: Option<String>,
        #[prost(int32, optional, tag = "2")]
        pub r#type: Option<i32>,
        #[prost(int64, optional, tag = "3")]
        pub payload_id: Option<i64>,
        #[prost(int64, optional, tag = "4")]
        pub size: Option<i64>,
        #[prost(string, optional, tag = "5")]
        pub mime_type: Option<String>,
        #[prost(int64, optional, tag = "6")]
        pub id: Option<i64>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct Introduction {
        #[prost(message, repeated, tag = "1")]
        pub file_metadata: Vec<FileMetadata>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ConnectionResponse {
        #[prost(int32, optional, tag = "1")]
        pub status: Option<i32>,
    }

    /// `qr_code_handshake_data` (field 4) is left out on purpose: with it the phone may take the
    /// file without asking.
    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct PairedKeyEncryption {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub signed_data: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub secret_id_hash: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct PairedKeyResult {
        #[prost(int32, optional, tag = "1")]
        pub status: Option<i32>,
    }
}

/// "Offline frames": what the connection carries once it is up.
pub mod offline {
    pub const V1: i32 = 1;
    pub const CONNECTION_REQUEST: i32 = 1;
    pub const CONNECTION_RESPONSE: i32 = 2;
    pub const PAYLOAD_TRANSFER: i32 = 3;
    pub const KEEP_ALIVE: i32 = 5;
    pub const DISCONNECTION: i32 = 6;
    pub const MEDIUM_WIFI_LAN: i32 = 5;
    pub const RESPONSE_ACCEPT: i32 = 1;
    pub const OS_LINUX: i32 = 100;
    pub const PACKET_DATA: i32 = 1;
    pub const PACKET_CONTROL: i32 = 2;
    pub const PACKET_ACK: i32 = 3;
    pub const PAYLOAD_BYTES: i32 = 1;
    pub const PAYLOAD_FILE: i32 = 2;
    pub const LAST_CHUNK: i32 = 1;

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct Frame {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub v1: Option<V1Frame>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct V1Frame {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub connection_request: Option<ConnectionRequest>,
        #[prost(message, optional, tag = "3")]
        pub connection_response: Option<ConnectionResponse>,
        #[prost(message, optional, tag = "4")]
        pub payload_transfer: Option<PayloadTransfer>,
        #[prost(message, optional, tag = "6")]
        pub keep_alive: Option<KeepAlive>,
        #[prost(message, optional, tag = "7")]
        pub disconnection: Option<Disconnection>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ConnectionRequest {
        #[prost(string, optional, tag = "1")]
        pub endpoint_id: Option<String>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub endpoint_name: Option<Vec<u8>>,
        #[prost(int32, repeated, packed = "false", tag = "5")]
        pub mediums: Vec<i32>,
        #[prost(bytes = "vec", optional, tag = "6")]
        pub endpoint_info: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct OsInfo {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ConnectionResponse {
        /// Deprecated in the definition, but still read by phones: 0 is "accept".
        #[prost(int32, optional, tag = "1")]
        pub status: Option<i32>,
        #[prost(int32, optional, tag = "3")]
        pub response: Option<i32>,
        #[prost(message, optional, tag = "4")]
        pub os_info: Option<OsInfo>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct PayloadHeader {
        #[prost(int64, optional, tag = "1")]
        pub id: Option<i64>,
        #[prost(int32, optional, tag = "2")]
        pub r#type: Option<i32>,
        #[prost(int64, optional, tag = "3")]
        pub total_size: Option<i64>,
        #[prost(bool, optional, tag = "4")]
        pub is_sensitive: Option<bool>,
        #[prost(string, optional, tag = "5")]
        pub file_name: Option<String>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct PayloadChunk {
        #[prost(int32, optional, tag = "1")]
        pub flags: Option<i32>,
        #[prost(int64, optional, tag = "2")]
        pub offset: Option<i64>,
        #[prost(bytes = "vec", optional, tag = "3")]
        pub body: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct ControlMessage {
        #[prost(int32, optional, tag = "1")]
        pub event: Option<i32>,
        #[prost(int64, optional, tag = "2")]
        pub offset: Option<i64>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct PayloadTransfer {
        #[prost(int32, optional, tag = "1")]
        pub packet_type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub payload_header: Option<PayloadHeader>,
        #[prost(message, optional, tag = "3")]
        pub payload_chunk: Option<PayloadChunk>,
        #[prost(message, optional, tag = "4")]
        pub control_message: Option<ControlMessage>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct KeepAlive {
        #[prost(bool, optional, tag = "1")]
        pub ack: Option<bool>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    #[prost(skip_debug)]
    pub struct Disconnection {
        #[prost(bool, optional, tag = "1")]
        pub request_safe_to_disconnect: Option<bool>,
        #[prost(bool, optional, tag = "2")]
        pub ack_safe_to_disconnect: Option<bool>,
    }
}
