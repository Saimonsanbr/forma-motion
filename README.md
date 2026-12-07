# forma-motion

> **Aviso:** Este é um **projeto amador e experimental em fase de testes** (`v0.2.0`). A API, o formato JSON de cena e os shaders podem mudar a qualquer momento.

**`forma-motion`** é um motorzinho leve de **animação e renderização 3D headless** escrito em **Rust (`wgpu`)**, pensado para **agentes de IA** gerarem animações 3D curtas (estilo Shorts/Reels 9:16) muito mais rápido e leve do que subir o Blender ou um Chromium/Three.js headless.

### Inspiração & Créditos
Este projeto foi criado **em cima da ideia e como companheiro do [Forma](https://github.com/wrong-nebula/forma)** (o motor original de modelagem 3D em Rust feito por [**wrong-nebula**](https://github.com/wrong-nebula)).
Enquanto o **Forma** brilha na modelagem sólida *watertight* e exportação `.glb` em milissegundos, o **`forma-motion`** experimenta adicionar uma camada leve de **câmera 3D multi-shot, iluminação com sombras, rigging/IK, expressões faciais e renderização direta para vídeo MP4**.

---

## Exemplo (Short estilo Blocky / Roblox)

Cena gerada 100% via JSON declarativo ([`examples/v02_chase_short.json`](examples/v02_chase_short.json)) — 255 frames (`8.5s @ 30fps`, `540×960`) renderizados em **2.14s (119.2 fps)** no Apple Silicon (Metal) com pipe direto pro `ffmpeg`:

<p align="center">
  <img src="assets/chase_short.gif" alt="Demo Short 3D — forma-motion" width="270" />
  &nbsp;&nbsp;&nbsp;
  <img src="assets/chase_storyboard.png" alt="Storyboard 3x3 gerado em 85ms" width="270" />
</p>

*À esquerda: resultado final em vídeo (`chase_short.gif`). À direita: **Storyboard 3×3** gerado em **~85 ms** em 1 único PNG para o agente de IA validar enquadramento, iluminação, pose e cortes de câmera antes de renderizar o `.mp4` final.*

---

## O que funciona hoje (`v0.2.0`)

- **Binário minúsculo (~4.9 MB) e 100% Headless:** roda direto na GPU via **`wgpu`** (Metal no macOS, Vulkan no Linux, DX12 no Windows) sem abrir janela.
- **Iluminação & Visual:**
  - PBR-lite Cook-Torrance (GGX) + suporte a transparência/alpha (*cutaways*) e materiais emissivos.
  - **Shadow Map 2048×2048** com filtro **PCF 3×3**.
  - **4× MSAA** nativo, céu procedural com sol e **Tone Mapping ACES**.
- **Câmera 3D Multi-Shot (9:16 nativo):**
  - Cortes de câmera na timeline (`dolly`, `orbit`, `look_at` rastreando nós em movimento, zoom de `fov` e `shake`).
- **Rigging Leve & Animação:**
  - Hierarquia pai→filho com pivôs locais, keyframes com easing (`linear`, `ease_in_out`, `ease_out_back`, etc.) e osciladores procedurais aditivos.
  - **2-Bone Analytical IK (`ik_2bone`):** lei dos cossenos + *pole vector* para braços/pernas alcançarem qualquer alvo 3D em movimento.
  - **`LookAt` Constraint (`look_at`):** cabeça/olhos acompanham alvos suavemente via SLERP.
  - **GPU Linear Blend Skinning (LBS) + `.glb` animado:** lê `JOINTS_0`, `WEIGHTS_0`, *inverse bind matrices* e animações de `.glb` (Mixamo, Blender, Forma) direto no vertex shader (incluindo sombras animadas).
- **Expressões Faciais & Sprites 2.5D:**
  - 7 expressões faciais cartoon procedurais (`neutral`, `happy`, `surprised`, `scared`, `angry`, `sad`, `talking`) animáveis por timestamp (`face_keys`).
  - Suporte a texturas PNG e modo `billboard: true` para sprites 2.5D no espaço 3D.
- **Fluxo pensado para Agentes de IA:**
  - `storyboard` → gera grade `3×3` com timestamps em ~50–100 ms.
  - `render` → envia frames RGBA da GPU direto via pipe para o `ffmpeg` (`h264_videotoolbox` no macOS / `libx264` no Linux/Windows), **zero PNGs intermediários no disco**.

---

## Benchmarks (Apple Silicon / Metal)

| Operação | Resultado |
|---|---:|
| **Tamanho do binário release** | **4.9 MB** |
| **Storyboard 3×3** (9 frames `360×640`, 4× MSAA + Shadow Map) | **50 – 95 ms** |
| **Vídeo 9:16** (`540×960 @ 30fps`, 255 frames / 8.5s → `.mp4`) | **2.14 s (119.2 fps)** |

---

## Como rodar localmente

### Pré-requisitos
- [Rust / Cargo](https://rustup.rs/) (1.82+)
- `ffmpeg` disponível no `PATH` (apenas para o comando `render` em `.mp4`)

### Compilar e testar

```bash
# 1. Compilar em release
cargo build --release

# 2. Gerar o Storyboard 3x3 (~85 ms)
./target/release/forma-motion storyboard examples/v02_chase_short.json -o output/storyboard.png

# 3. Renderizar o vídeo MP4 9:16 (~2.1 s)
./target/release/forma-motion render examples/v02_chase_short.json -o output/chase_short.mp4

# 4. Renderizar um único frame em um tempo específico
./target/release/forma-motion frame examples/v02_chase_short.json -t 4.25 -o output/frame.png
```

---

## Outros exemplos incluídos

Veja a pasta [`examples/`](examples/README.md):
- [`examples/v02_chase_short.json`](examples/v02_chase_short.json) — Short blocky completo com 4 câmeras (caminhada até a câmera, 2-Bone IK no orbe, aparição do monstro e perseguição por cima das costas do monstro).
- [`examples/v02_ik_story.json`](examples/v02_ik_story.json) — Demo focado em 2-Bone IK, `LookAt` e troca de expressões faciais.
- [`examples/quicksand_cutaway.json`](examples/quicksand_cutaway.json) — Cena estilo explicativo científico com pôr do sol e bloco de corte transversal translúcido.
- [`examples/blocky_short.json`](examples/blocky_short.json) — Primeiro protótipo v0.1 com 4 cortes de câmera e relógio despertador.
- [`examples/forma_desk_orbit.json`](examples/forma_desk_orbit.json) — Exemplo importando uma cena `.glb` multi-objeto gerada pelo [Forma](https://github.com/wrong-nebula/forma).

---

## Próximos passos (ideias para v0.3)
- Bloom real em pós-processamento + SSAO.
- Callouts / infográficos 3D→2D ancorados em objetos (estilo vídeos explicativos).
- Double-buffered GPU readback (para passar de 200+ fps no render).
- Servidor **MCP** enxuto (3–4 tools) para agentes de IA pilotarem cenas diretamente.
