/// A message with every kind of formatting there is, as in `apps/web/mock/scenario.ts`.
const everyMark = '''
## Guia de instalação

Revisei os passos no *torre* e troquei a ~~versão 1~~ **versão 2** em `install.sh`:
- o caminho antigo saiu
- o aviso ficou **antes** do comando
  - em português
  - em inglês

1. Baixe o arquivo
2. Rode o comando abaixo

```sh
curl --fail --location --output lume.tar.gz https://lume.example/baixar/lume-2.4.0-linux-arm64.tar.gz
tar -xf lume.tar.gz
```

| Sistema | Tamanho | Situação no último teste |
|---|--:|---|
| Linux ARM | 48 MB | passou |
| Android | 112 MB | passou depois de repetir |

> O instalador não pede senha.

---

Falta revisar [o guia do Android](https://lume.example/guias/android).
O resto está em https://lume.example/guias e já foi lido.''';
