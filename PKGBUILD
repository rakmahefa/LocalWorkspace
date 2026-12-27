# Maintainer: LocalWorkspace contributors
pkgname=localworkspace
pkgver=0.1.0
pkgrel=1
pkgdesc="Fast, lossless local workspace engine for AI assistants"
arch=('x86_64' 'aarch64')
url="https://github.com/rakmahefa/LocalWorkspace"
license=('MIT')
depends=('glibc' 'gcc-libs')
makedepends=('rust')
install=localworkspace.install
source=("${url}/archive/refs/tags/v${pkgver}.tar.gz")
sha256sums=('SKIP')

build() {
    cd "$srcdir"/LocalWorkspace-*
    cargo build --release
}

check() {
    cd "$srcdir/LocalWorkspace-$pkgver"
    cargo test --all-targets
}

package() {
    cd "$srcdir/LocalWorkspace-$pkgver"

    install -Dm755 target/release/localworkspace "$pkgdir/usr/bin/localworkspace"
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
    install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
}
