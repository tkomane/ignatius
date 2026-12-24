# Third-Party Notices

This file records third-party copyright, attribution, and license notices for
the C code, font and changed driver in Ignatius binaries. The notices of the
Rust crates are in `THIRD_PARTY_LICENSES.txt`. For the complete
locked Rust crate inventory of any release candidate, see the CycloneDX 1.5
SBOM (`ignatius-<version>-<target>.cdx.json`) generated from `Cargo.lock`.

Release archives contain only the single root executable binary (`ignatius` or
`ignatius.exe`). Both files are distributed in the source repository and are to be
attached alongside release sidecars (`SHA256SUMS`, `release-manifest.json`).

---

## AWS Libcrypto (`aws-lc-rs` 1.20.0 / `aws-lc-sys` 0.48.0)

Ignatius uses `rustls` with the `aws-lc-rs` cryptographic provider for TLS and
hybrid post-quantum key exchange (`X25519MLKEM768`). AWS-LC is a fork of
BoringSSL, which is itself a fork of OpenSSL. Content from these and other
sources retains its original licensing as recorded in the `aws-lc-sys` 0.48.0
`LICENSE` file and reproduced below.

### AWS-LC

```text
Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
SPDX-License-Identifier: Apache-2.0 OR ISC
```

### BoringSSL

```text
Copyright (c) 2014-2024 Google Inc.
SPDX-License-Identifier: ISC
```

Additional individual contributions to BoringSSL-derived code under the ISC
license:

- Brian Smith (Copyright 2016)
- Robert Nagy (Copyright 2022)
- Arm Ltd (Copyright 2020)

```text
Copyright (c) 2025-2026 Google Inc.
SPDX-License-Identifier: Apache-2.0
```

### OpenSSL

Code derived from the OpenSSL project is licensed under the Apache License,
Version 2.0:

```text
Copyright (c) 1998-2011 The OpenSSL Project. All rights reserved.
SPDX-License-Identifier: Apache-2.0
```

Some OpenSSL-derived files also carry the original SSLeay copyright:

```text
Copyright (c) 1995-1998 Eric Young (eay@cryptsoft.com). All rights reserved.
SPDX-License-Identifier: Apache-2.0
```

Portions of OpenSSL-derived code include contributions from:

- Sun Microsystems, Inc. (Copyright 2002)
- Nokia (Copyright 2005)
- Intel Corporation (Copyright 2012-2021)

These contributions are covered under the Apache-2.0 license.

### `mlkem-native`

```text
Copyright (c) The mlkem-native project authors.
SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
```

### `mldsa-native`

```text
Copyright (c) The mldsa-native project authors.
SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT
```

### Third-party libraries compiled into libcrypto/libssl

#### Fiat Cryptography

See `third_party/fiat/LICENSE` in `aws-lc-sys`:

```text
Copyright (c) 2015-2020 the fiat-crypto authors.
SPDX-License-Identifier: MIT
```

#### `s2n-bignum`

See `third_party/s2n-bignum/s2n-bignum-imported/LICENSE` in `aws-lc-sys`:

```text
Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT-0
```

ML-KEM/SHA3 code within `s2n-bignum` is licensed as `Apache-2.0 OR ISC OR MIT`
(with attribution), sourced from the `mlkem-native` project.

#### Jitter Entropy RNG

See `third_party/jitterentropy/jitterentropy-library/LICENSE` in `aws-lc-sys`.
The Jitter Entropy library is dual-licensed under a BSD-style license and the
GNU General Public License Version 2. Amazon expressly elects to distribute the
package under the 3-Clause BSD License and NOT under GNU General Public License
Version 2.

```text
Copyright (C) 2017 - 2025, Stephan Mueller <smueller@chronox.de>.
SPDX-License-Identifier: BSD-3-Clause
```

#### Keccak / AES Reference Implementations

Public domain (CC0) contributions:
<https://creativecommons.org/public-domain/cc0>

Code from sources and by authors listed in comments on top of the respective
files in `aws-lc-sys`.

---

## Bundled Symbols Nerd Font Mono (`assets/fonts/SymbolsNerdFontMono-Regular.ttf`)

Ignatius embeds Nerd Fonts Symbols Only v3.5.1 via `include_bytes!` for offline
first-run font setup.

- Upstream: <https://github.com/ryanoasis/nerd-fonts/releases/tag/v3.5.1>
- Copyright: Copyright (c) 2014 Ryan L McIntyre
- License: MIT
- SHA-256: `fe471e538392f51910faab985fa8e192a39dd3426125edd15b71b3680df0e749`

---

## Vendored `tokio-postgres` (`vendor/tokio-postgres`, version 0.7.18)

Ignatius vendors `tokio-postgres` 0.7.18 in `vendor/tokio-postgres`.

- Copyright: Copyright (c) 2016 Steven Fackler and contributors
- License: `MIT OR Apache-2.0` (see `vendor/tokio-postgres/LICENSE-MIT` and
  `vendor/tokio-postgres/LICENSE-APACHE`)

---

## License Texts Referenced Above

### Apache License 2.0

Licensed under the Apache License, Version 2.0 (the "License"). You may obtain a
copy of the License at <http://www.apache.org/licenses/LICENSE-2.0>. The full
text is included in `vendor/tokio-postgres/LICENSE-APACHE` and in the
`aws-lc-sys` 0.48.0 crate `LICENSE` file.

### ISC License

```text
Permission to use, copy, modify, and/or distribute this software for
any purpose with or without fee is hereby granted, provided that the
above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL
WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE
AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL
DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR
PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER
TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.
```

### MIT License

```text
Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### BSD 3-Clause License

```text
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived
   from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### MIT No Attribution (MIT-0)

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

No warranties or liabilities, above or implied.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
