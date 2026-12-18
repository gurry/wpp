// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

use wpp::{Level, trace, wpp_control_guids};

#[derive(wpp::WppField)]
#[repr(u16)]
enum State {
    Unknown = 0,
    Started = 4,
    Done,
    Failed = 32,
}

wpp_control_guids!(
    FirstProvider "4f155ca6-2992-42e3-a2b6-8fde20cf6ba7" { General, Io }
    SecondProvider "49e3608a-7574-40c4-a3d9-83f5822329d1" { Data }
);

fn main() {
    trace!(
        Level::Info,
        FirstProvider::Keyword::General,
        " u32_val: {}, str_val: {}, state: {}",
        42u32,
        "hello",
        State::Started
    );
    trace!(Level::Info, SecondProvider::Keyword::Data, "Started");
}
