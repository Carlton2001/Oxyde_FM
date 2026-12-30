use super::*;
use crate::utils::archive_io_protocol::{
    encode_memory, Format, Limits, Quality, MAX_ENCODE_MEMORY,
};

#[test]
fn an_encoder_gets_what_its_operation_grants_and_a_decoder_never_more_than_one_gibibyte() {
    let limits = Limits {
        entries: 10,
        bytes: 1024,
        depth: 8,
        seconds: 30,
        decoded: 1024,
    };
    for format in [Format::Zip, Format::SevenZip, Format::Tar, Format::TarZst] {
        for memory in [encode_memory(format), MAX_ENCODE_MEMORY] {
            let encode = Operation::Encode {
                format,
                quality: Quality::Normal,
                entries: 1,
                output_limit: 2048,
                memory,
                password: None,
                comment: Vec::new(),
                limits,
            };
            assert_eq!(worker_memory(&encode) as u64, memory);
            let sized = worker_memory(&sized(encode)) as u64;
            assert!((MEMORY_BYTES as u64..=MAX_ENCODE_MEMORY).contains(&sized));
        }
        let decode = Operation::Decode {
            format,
            source_size: 1024,
            selected: None,
            stream_name: None,
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            password: None,
            extras: false,
            limits,
        };
        assert_eq!(worker_memory(&sized(decode.clone())), MEMORY_BYTES);
        assert_eq!(sized(decode.clone()), decode);
    }
}
