# forma-motion

> **Aviso:** Este é um **projeto amador e experimental em fase de testes** (`v0.3.0`). Nada aqui foi feito para ganhar o Oscar de efeitos visuais — a API, o formato JSON de cena e os shaders podem mudar (ou quebrar de um jeito engraçado) a qualquer momento.

**`forma-motion`** é um motorzinho leve de **animação e renderização 3D headless** escrito em **Rust (`wgpu`)**, pensado para **agentes de IA** gerarem animações 3D curtas (estilo Shorts/Reels 9:16) muito mais rápido e leve do que subir o Blender ou um Chromium/Three.js headless. **(E muito mais meme também, não leve esse projeto tão a sério. Tudo bem ser feio, ele renderiza mais rápido.)**

### Inspiração & Créditos
Este projeto foi criado **em cima da ideia e como companheiro do [Forma](https://github.com/wrong-nebula/forma)** (o motor original e muito mais sério de modelagem 3D em Rust feito por [**wrong-nebula**](https://github.com/wrong-nebula)).
Enquanto o **Forma** faz modelagem sólida *watertight* bonita e séria em milissegundos, o **`forma-motion`** é o primo caótico que adiciona **câmera 3D multi-shot, iluminação com sombras, rigging/IK, carinhas cartoon, Picture-in-Picture, overlays de jornal e renderização direta pra MP4** — priorizando velocidade absurda sobre fotorrealismo.

---

## Exemplos

### 1. Plantão 24H / React de Telejornal (`v0.3.0` — PiP + Overlays TrueType)

Duas cenas 3D renderizadas simultaneamente ([`examples/news_react_short.json`](examples/news_react_short.json) + [`examples/news_accident_pip.json`](examples/news_accident_pip.json)): câmera fixa no âncora de terno com globo girando atrás, quadro **Picture-in-Picture (`pip`)** em cima da cabeça mostrando o acidente na estrada com 3 cortes de câmera (dashcam → impacto com pneu voando → câmera aérea), selo **`● LIVE`** piscando, banner **`URGENTE`** e ticker rolando embaixo com acentos em português — **270 frames (`9.0s @ 30fps`, `540×960`) renderizados em 3.54s (76.3 fps)**:

<p align="center">
  <img src="assets/news_react.gif" alt="Demo Plantão 24H — forma-motion v0.3" width="270" />
  &nbsp;&nbsp;&nbsp;
  <img src="assets/news_react_storyboard.png" alt="Storyboard 3x3 Plantão 24H gerado em 110ms" width="270" />
</p>

---

### 2. Short estilo Blocky / Roblox (`v0.2.0` — 2-Bone IK + Multi-Shot)

Cena gerada 100% via JSON declarativo ([`examples/v02_chase_short.json`](examples/v02_chase_short.json)) — **255 frames (`8.5s @ 30fps`, `540×960`) renderizados em 2.14s (119.2 fps)** no Apple Silicon (Metal) com pipe direto pro `ffmpeg`:

<p align="center">
  <img src="assets/chase_short.gif" alt="Demo Short 3D — forma-motion" width="270" />
  &nbsp;&nbsp;&nbsp;
  <img src="assets/chase_storyboard.png" alt="Storyboard 3x3 gerado em 85ms" width="270" />
</p>

*À esquerda: obra-prima de boneco quadrado fugindo de um dinossauro verde (`chase_short.gif`). À direita: **Storyboard 3×3** gerado em **~85 ms** em 1 único PNG para o agente de IA olhar, perceber que colocou a câmera dentro da parede, corrigir e só depois renderizar o `.mp4` final.*

---

## O que funciona hoje (`v0.3.0`)

- **Binário minúsculo (~5.0 MB) e 100% Headless:** roda direto na GPU via **`wgpu`** (Metal no macOS, Vulkan no Linux, DX12 no Windows) sem abrir janela nem derreter sua RAM.
- **Picture-in-Picture Multi-Cena (`pip`):** renderiza uma segunda cena 3D completa (com suas próprias câmeras, luzes e animações) dentro de um retângulo configurável sobre a cena principal — ideal para vídeos de react, telejornais e *dashcams*.
- **Overlays 2D & Tipografia TrueType (`ab_glyph`):**
  - Textos nítidos com acentos em português (`Ú`, `Í`, `Ç`, `Ã`, `Ó`) usando fonte TrueType do sistema ou customizada.
  - **`badge`** (ex: **`● LIVE`** piscando), **`banner`** com tag colorida (`URGENTE`), **`ticker`** (*marquee* rolando com relógio fixo) e **`caption`** (legendas sincronizadas com contorno estilo Shorts/TikTok).
- **Iluminação & Visual ("feio charmoso, mas rápido"):**
  - PBR-lite Cook-Torrance (GGX) + transparência/alpha (*cutaways*) e materiais emissivos.
  - **Shadow Map 2048×2048** com filtro **PCF 3×3**.
  - **4× MSAA** nativo, céu procedural com sol e **Tone Mapping ACES**.
- **Câmera 3D Multi-Shot (9:16 nativo):**
  - Cortes de câmera na timeline (`dolly`, `orbit`, `look_at` rastreando nós em movimento, zoom de `fov` e `shake` pra dar aquele drama de filme B).
- **Rigging Leve & Animação (sem precisar abrir o Blender):**
  - Hierarquia pai→filho com pivôs locais, keyframes com easing (`linear`, `ease_in_out`, `ease_out_back`, etc.) e osciladores procedurais aditivos.
  - **2-Bone Analytical IK (`ik_2bone`):** lei dos cossenos + *pole vector* para braços/pernas alcançarem qualquer alvo 3D em movimento sem chutar ângulo de cotovelo na mão.
  - **`LookAt` Constraint (`look_at`):** cabeça/olhos acompanham alvos suavemente via SLERP.
  - **GPU Linear Blend Skinning (LBS) + `.glb` animado:** lê `JOINTS_0`, `WEIGHTS_0`, *inverse bind matrices* e animações de `.glb` (Mixamo, Blender, Forma) direto no vertex shader (com sombras animadas!).
- **Expressões Faciais & Sprites 2.5D:**
  - 7 carinhas cartoon desenhadas no código (`neutral`, `happy`, `surprised`, `scared`, `angry`, `sad`, `talking`) trocáveis por timestamp (`face_keys`).
  - Suporte a texturas PNG e modo `billboard: true` para sprites 2.5D que encaram a câmera.
- **Fluxo pensado para Agentes de IA (+ Áudio opcional):**
  - `storyboard` → gera grade `3×3` com timestamps em ~50–110 ms.
  - `render` → joga frames RGBA da GPU direto via pipe para o `ffmpeg` (`h264_videotoolbox` no macOS / `libx264` no Linux/Windows), **zero PNGs entupindo seu disco**, com suporte opcional a `--audio trilha.mp3` (ou `"audio"` no JSON).

---

## Benchmarks (Apple Silicon / Metal)

| Operação | Resultado |
|---|---:|
| **Tamanho do binário release** | **5.0 MB** *(menor que um meme em GIF)* |
| **Storyboard 3×3 (1 cena)** (9 frames `360×640`, 4× MSAA + Shadow Map) | **50 – 95 ms** |
| **Storyboard 3×3 (2 cenas + PiP + Overlays)** (9 frames) | **~110 ms** |
| **Vídeo 9:16 (1 cena)** (`540×960 @ 30fps`, 255 frames / 8.5s → `.mp4`) | **2.14 s (119.2 fps)** |
| **Vídeo 9:16 (2 cenas + PiP + Ticker)** (`540×960 @ 30fps`, 270 frames / 9.0s → `.mp4`) | **3.54 s (76.3 fps)** |

---

## Como rodar localmente

### Pré-requisitos
- [Rust / Cargo](https://rustup.rs/) (1.82+)
- `ffmpeg` disponível no `PATH` (só para o comando `render` em `.mp4`)

### Compilar e testar

```bash
# 1. Compilar em release
cargo build --release

# 2. Gerar o Storyboard 3x3 do Plantão 24H (~110 ms)
./target/release/forma-motion storyboard examples/news_react_short.json -o output/news_storyboard.png

# 3. Renderizar o vídeo MP4 9:16 (~3.5 s, ou passe --audio som.mp3 se quiser áudio)
./target/release/forma-motion render examples/news_react_short.json -o output/news_react_short.mp4

# 4. Renderizar o Short de perseguição Blocky (~2.1 s)
./target/release/forma-motion render examples/v02_chase_short.json -o output/chase_short.mp4

# 5. Renderizar um único frame em um tempo específico
./target/release/forma-motion frame examples/news_react_short.json -t 4.5 -o output/frame.png
```

---

## Outros exemplos incluídos

Veja a pasta [`examples/`](examples/README.md):
- [`examples/news_react_short.json`](examples/news_react_short.json) + [`examples/news_accident_pip.json`](examples/news_accident_pip.json) — Telejornal react 9:16 com PiP de acidente 3D, selo `LIVE`, banner `URGENTE` e ticker rolando.
- [`examples/v02_chase_short.json`](examples/v02_chase_short.json) — Short blocky completo com 4 câmeras (caminhada até a câmera, 2-Bone IK no orbe, aparição do monstro e perseguição por cima das costas do monstro).
- [`examples/v02_ik_story.json`](examples/v02_ik_story.json) — Demo focado em 2-Bone IK, `LookAt` e troca de expressões faciais.
- [`examples/quicksand_cutaway.json`](examples/quicksand_cutaway.json) — Cena estilo explicativo científico com pôr do sol e bloco de corte transversal translúcido.
- [`examples/blocky_short.json`](examples/blocky_short.json) — Primeiro protótipo v0.1 com 4 cortes de câmera e relógio despertador.
- [`examples/forma_desk_orbit.json`](examples/forma_desk_orbit.json) — Exemplo importando uma cena `.glb` multi-objeto gerada pelo [Forma](https://github.com/wrong-nebula/forma).

---

## Próximos passos (se o projeto não virar só piada interna)
- Bloom real em pós-processamento + SSAO.
- Callouts / infográficos 3D→2D ancorados em objetos (estilo vídeos explicativos).
- Double-buffered GPU readback (para passar de 200+ fps no render).
- Servidor **MCP** enxuto (3–4 tools) para agentes de IA dirigirem seus próprios Shorts duvidosos.
