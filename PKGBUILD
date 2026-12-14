# Maintainer: LocalWorkspace contributors
pkgname=localworkspace
pkgver=0.1.0
pkgrel=6
pkgdesc="Local MCP workspace service for AI assistants"
arch=('x86_64')
url="https://github.com/rakmahefa/LocalWorkspace"
license=('MIT')
depends=('python>=3.14' 'python<3.15' 'python-pip' 'bash' 'util-linux' 'ca-certificates')
makedepends=('python-build' 'python-hatchling' 'python-wheel')
# Pin an immutable upstream snapshot; update _commit and sha256sums with each source release.
_commit=d7dc2bc787e58be3f33c66cfac7a87b769994f9e
source=(
    "$pkgname-$pkgver.tar.gz::https://github.com/rakmahefa/LocalWorkspace/archive/$_commit.tar.gz"
    'requirements.lock'
    'localworkspace-launcher'
)
sha256sums=(
    '6310c3df14c92700937666691c3f44b605209a9b1ea12911249ff1c012eaeae8'
    '1d6269048b661afd370c8733711938daa006f5276b948ea44259e698fa224151'
    '576f61988fbf52aa8adc291315190a40bdefcb388fdec7d6f57b9fbbacd92d25'
)

build() {
    cd "$srcdir/LocalWorkspace-$_commit"
    local source_version
    source_version=$(sed -n 's/^[[:space:]]*__version__[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' src/localworkspace/__init__.py)
    if [[ "$source_version" != "$pkgver" ]]; then
        error "pkgver $pkgver does not match source version $source_version"
        return 1
    fi
    python -m build --wheel --no-isolation
}

package() {
    cd "$srcdir/LocalWorkspace-$_commit"
    install -Dm644 "dist/$pkgname-$pkgver-py3-none-any.whl" \
        "$pkgdir/usr/share/$pkgname/$pkgname-$pkgver-py3-none-any.whl"
    install -Dm644 "$srcdir/requirements.lock" \
        "$pkgdir/usr/share/$pkgname/requirements.lock"
    install -Dm755 "$srcdir/localworkspace-launcher" \
        "$pkgdir/usr/bin/localworkspace"
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}
