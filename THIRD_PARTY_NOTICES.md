# Third-party notices

The Huginn Client is licensed under AGPL-3.0-or-later. Release binaries include
the following third-party components under their own licenses. Reproduce the
notices below when distributing binaries.

## vp8-encoder and vp8-decoder

The pure-Rust VP8 codec crates are distributed under
`(MIT OR Apache-2.0) AND BSD-3-Clause`. They use tables and routines from the
reference decoder published in RFC 6386, "VP8 Data Format and Decoding Guide",
Section 20. That code and the tables taken from it are distributed under the
following licence (RFC 6386 Section 20.26, reproduced verbatim):

```text
Copyright (c) 2010, 2011, Google Inc.  All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

o  Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

o  Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the
   distribution.

o  Neither the name of Google nor the names of its contributors may
   be used to endorse or promote products derived from this software
   without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING,
BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS
OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED
AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY
WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```

## nokhwa

Camera enumeration and capture use `nokhwa` and its native backends, licensed
under Apache-2.0.

## xcap

Screen enumeration and capture use `xcap`, licensed under Apache-2.0.

## Opus

Voice audio uses `opus`/`opusic-sys` with bundled libopus, licensed under
BSD-3-Clause. See the crate's `COPYING` file for the full notice.

## WebRTC

Voice and video use the `webrtc`/`rtc` crates, licensed under MIT/Apache-2.0.
