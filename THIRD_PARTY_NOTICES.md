# Third-Party Notices

## FreeRDP

The Flatpak bundle ships a build of FreeRDP
(https://pub.freerdp.com/releases/, https://github.com/FreeRDP/FreeRDP), whose
`xfreerdp3` client is what an RDP session starts on Linux.

Copyright the FreeRDP project contributors.

Licensed under the Apache License, Version 2.0:
https://www.apache.org/licenses/LICENSE-2.0

## Twemoji

Color emoji graphics are provided by Twemoji.

Copyright 2020 Twitter, Inc. and other contributors.

The graphics are licensed under the Creative Commons Attribution 4.0
International License: https://creativecommons.org/licenses/by/4.0/

Twemoji project: https://github.com/jdecked/twemoji

## iTerm2-Color-Schemes

The built-in terminal colour schemes (Settings › Terminal colours) take their
colour values from iTerm2-Color-Schemes.

Copyright (c) 2011 to Present Mark Badolato

Licensed under the MIT License:

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

Project: https://github.com/mbadolato/iTerm2-Color-Schemes

## OpenH264

The remote desktop decodes H.264 (AVC420 / AVC444) with Cisco's OpenH264. The
released packages ship Cisco's own binary (OpenH264 2.7.0, fetched from
https://ciscobinary.openh264.org by `scripts/fetch_openh264.sh`), which the app
loads at runtime and checks against the published SHA-256 before using. It is
also where the H.264 patent coverage comes from: Cisco's binaries carry it,
builds compiled from source do not.

Copyright (c) 2013, Cisco Systems
All rights reserved.

Licensed under the BSD 2-Clause License:
https://opensource.org/licenses/BSD-2-Clause

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Note: the packages ship Cisco's prebuilt binary rather than a build of their
source, so the royalty coverage Cisco grants to users of those binaries applies
(https://www.openh264.org/faq.html). The BSD license above is unchanged.
