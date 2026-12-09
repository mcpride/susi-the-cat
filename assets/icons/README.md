# Icons

The icons of the user interface are [Lucide](https://lucide.dev/icons) icons, version 1.89.0,
unchanged from `icons/<name>.svg` of the tag `1.89.0` of
[lucide-icons/lucide](https://github.com/lucide-icons/lucide). Licence: ISC, some icons MIT (Feather),
see [LICENSE](LICENSE).

To add an icon, copy its SVG from the same tag into this folder and add it to `icons!` in
`apps/susi/src/icons.rs`. Then run `cargo xtask help`: the user guide shows the same icons
(`<span class="icon <name>"></span>`), from `docs/user/theme/icons.css`, which is generated from
this folder.
