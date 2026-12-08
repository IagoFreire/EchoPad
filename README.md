# EchoPad

Soundboard para Windows que toca áudios **no seu microfone** em qualquer app de voz
ou chamada, com atalhos globais que funcionam dentro do jogo e um **replay** que grava
sempre os últimos segundos do que você ouve.

Feito em Rust com [egui](https://github.com/emilk/egui) (interface),
[cpal](https://github.com/RustAudio/cpal) (áudio WASAPI) e
[rodio/symphonia](https://github.com/RustAudio/rodio) (decodificação).

---

## Índice

- [Como funciona](#como-funciona)
- [Instalação](#instalação)
- [Configurar o app de voz](#configurar-o-app-de-voz)
- [Usando](#usando)
- [Onde ficam os arquivos](#onde-ficam-os-arquivos)
- [Compilar do código](#compilar-do-código)
- [Gerar o instalador](#gerar-o-instalador)
- [Arquitetura](#arquitetura)
- [Problemas comuns](#problemas-comuns)
- [VB-Cable e licença](#vb-cable-e-licença)

---

## Como funciona

```
 seus sons ─┐
            ├─► mixer ─► CABLE Input (VB-Cable) ─► CABLE Output ─► app de voz (microfone)
 seu mic  ──┘     │
                  └────► seu fone (monitor, opcional)
```

O EchoPad não mexe no seu microfone de verdade. Ele toca os sons (e, se você quiser,
repassa a sua voz) num **cabo de áudio virtual**, o [VB-Cable](https://vb-cable.com).
No app de voz você escolhe o *CABLE Output* como microfone, e quem está na chamada ouve sua
voz e os sons juntos.

## Instalação

### Instalador (recomendado)

Baixe o `EchoPad-Setup.exe` da [última release](../../releases/latest) e execute.

1. Pede permissão de administrador (o driver do VB-Cable exige).
2. **Instala o VB-Cable primeiro.** Se ele já estiver no PC, a opção vem desmarcada.
3. Instala o EchoPad em *Arquivos de Programas*, com atalho no Menu Iniciar
   (e na Área de Trabalho, se marcar).
4. Cria a pasta `Documentos\EchoPad\Gravações` para os replays.
5. **Pede para reiniciar** quando o VB-Cable foi instalado: o microfone virtual só
   aparece depois de reiniciar.

### Versão portátil

Baixe o `EchoPad.exe` da release e coloque numa pasta. Para deixar **tudo** (configurações e
replays) ao lado do exe, crie uma pasta chamada `dados` na mesma pasta:

```
EchoPad\
├── EchoPad.exe
└── dados\        ← com essa pasta, o EchoPad entra no modo portátil
```

Na versão portátil você precisa instalar o VB-Cable à parte: baixe em
[vb-cable.com](https://vb-cable.com), descompacte, rode `VBCABLE_Setup_x64.exe` como
administrador e reinicie o PC.

**Requisitos:** Windows 10 ou 11, 64 bits.

## Configurar o app de voz

Nas configurações de áudio do app de voz ou chamada, escolha como **microfone / dispositivo
de entrada** o **CABLE Output (VB-Audio Virtual Cable)**.

Se quiser que seus amigos ouçam sua voz junto com os sons, deixe ligado
**“Enviar meu microfone junto”** no EchoPad (barra lateral → *Sua voz*).

> Dica: no app de voz, desligue a *supressão de ruído* e ajuste a *sensibilidade de entrada*,
> senão os sons podem ser cortados como se fossem ruído.

## Usando

### Mesa de sons

| Ação | Como |
| --- | --- |
| Adicionar sons | **+ Adicionar sons** no topo, ou arraste arquivos para a janela (mp3, wav, ogg, flac, m4a, aac) |
| Tocar / parar | Clique no botão do som |
| Reordenar | Arraste um botão para outra posição |
| Volume, renomear, atalho, remover | Clique com o botão direito no botão |
| Cortar início e fim | Botão direito → **✂ Editar início e fim** (arraste as marcas na onda; *Espaço* ouve o trecho) |
| Buscar | Campo de busca acima dos sons (filtra a mesa ou os gravados) |

A faixa **PRONTO / TOCANDO** mostra o que está tocando, com progresso e botão de parar.

### Atalhos globais

Funcionam com o jogo em tela cheia ou com outro app em foco.

- **Atalho de um som:** botão direito no som → **⌨ Definir atalho**.
- **Parar tudo:** barra lateral → *Reprodução* → *Atalho “Parar tudo”*.
- **Replay:** barra lateral → *Replay* → *Salvar replay* / *Tocar último replay*.

Aceita **F1–F24** sozinhas, ou qualquer tecla combinada com **Ctrl / Alt / Shift**
(letras sozinhas não, para não sequestrar a digitação).

### Barra de título

| Botão | O que faz |
| --- | --- |
| **🎧 Só pra mim** | Os sons tocam só no seu fone e **não** vão para o microfone. Fica amarelo quando ligado. |
| **⟳** | Procura de novo microfones, fones e o cabo virtual (use depois de plugar um headset). |
| **⏹ Parar tudo** | Para todos os sons em todas as saídas. |

### Replay (gravação contínua)

Barra lateral → **Replay** → *Gravar continuamente*.

- Grava sempre os últimos **5 a 120 segundos** (padrão 10 s) do que você **ouve** no PC
  (chamada, jogo…) e, se marcar *Incluir minha voz*, do seu microfone.
- **Salvar replay** (atalho ou *Salvar agora*) grava esse trecho num `.wav`.
- **Tocar último replay** toca o último salvo no microfone.
- Mudar o tempo gravado reinicia a gravação (o trecho anterior é descartado).

### Gravados

Aba **Gravados** ao lado de **Mesa**:

- Lista os replays salvos, do mais novo para o mais antigo, com duração.
- ▶ toca, **+ Mesa** adiciona à mesa de sons. Os que já estão na mesa mostram **✓ Na mesa**.
- Marque vários (ou *Selecionar todos*) e **Apagar**: eles vão para a **Lixeira** do Windows.
  Se algum estiver na mesa, o EchoPad avisa antes.

### Barra lateral

| Seção | Opções |
| --- | --- |
| Microfone virtual | Status do cabo, qual dispositivo usar, volume enviado e medidor |
| Sua voz | Enviar o microfone junto, qual microfone, volume da voz |
| Monitor | Ouvir os sons também no seu fone, qual saída, volume local |
| Replay | Gravação contínua, tempo, atalhos, salvar, abrir pasta, ver gravados |
| Reprodução | Permitir sons sobrepostos, atalho “Parar tudo” |

## Onde ficam os arquivos

| | Instalado | Portátil (pasta `dados` ao lado do exe) |
| --- | --- | --- |
| Configuração | `%APPDATA%\EchoPad\config.json` | `dados\config.json` |
| Replays | `Documentos\EchoPad\Gravações` | `dados\replays` |

Desinstalar **não** apaga suas gravações nem a configuração.

A configuração é um JSON simples (exemplo):

```json
{
  "sounds": [
    { "id": 1, "name": "Exemplo", "path": "C:\\Sons\\exemplo.mp3", "volume": 1.0,
      "hotkey": { "ctrl": false, "shift": false, "alt": false, "key": "F5" },
      "trim": { "start": 0.0, "end": null } }
  ],
  "audio": {
    "virtual_device": null, "monitor_device": null, "monitor_enabled": true,
    "input_device": null, "passthrough": true, "only_me": false,
    "virtual_gain": 1.0, "monitor_gain": 1.0, "mic_gain": 1.0
  },
  "replay": { "enabled": true, "include_mic": true, "seconds": 10,
              "save_hotkey": null, "play_hotkey": null },
  "allow_overlap": true,
  "stop_hotkey": null,
  "next_id": 2
}
```

Dispositivos `null` = detectar automaticamente / usar o padrão do Windows.

**Levar a mesa da versão portátil para a instalada:** feche o EchoPad, copie
`dados\config.json` para `%APPDATA%\EchoPad\config.json` e os `.wav` de `dados\replays` para
`Documentos\EchoPad\Gravações`. Se a mesa usa replays, troque nos caminhos do JSON a pasta
`dados\replays` por `Documentos\EchoPad\Gravações`.

## Compilar do código

Requisitos: [Rust](https://rustup.rs) estável no Windows.

```powershell
cargo test             # 46 testes (mixer, replay, cortes, atalhos, config…)
cargo build --release  # target\release\echopad.exe
```

O `build.rs` gera o ícone (`src/icon_art.rs`, desenhado em código) e o embute no `.exe`.

## Gerar o instalador

Requisitos: [Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install JRSoftware.InnoSetup`) e o pacote do VB-Cable descompactado
(`VBCABLE_Driver_Pack46`, por padrão procurado em `Downloads`).

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
# ou apontando para outro lugar:
powershell -ExecutionPolicy Bypass -File installer\build.ps1 -CablePack D:\VBCABLE_Driver_Pack46
```

O script compila em release, copia o exe, o ícone e o pacote do VB-Cable para
`installer\stage` e gera `installer\Output\EchoPad-Setup.exe`. As pastas `stage` e `Output`
ficam fora do git (o pacote do VB-Cable **não** é versionado).

O roteiro do instalador está em [`installer/EchoPad.iss`](installer/EchoPad.iss):
o VB-Cable é instalado antes dos arquivos do EchoPad (`AfterInstall`), em modo silencioso
(`-i -h`) com o instalador oficial como plano B, e `NeedRestart` pede o reinício.

## Arquitetura

```
src/
├── main.rs            janela (sem bordas nativas), ícone
├── config.rs          Config/Sound/Trim/ReplaySettings, JSON, pastas (portátil × instalado)
├── hotkeys.rs         atalhos globais (global-hotkey) → tocar, parar, salvar/tocar replay
├── icon_art.rs        ícone desenhado em código (usado também pelo build.rs)
├── audio/
│   ├── mod.rs         Player (toca em todas as saídas) e Engine (abre dispositivos numa thread)
│   ├── mixer.rs       OutputState: vozes + microfone mixados no callback de áudio
│   ├── devices.rs     streams cpal: saídas, microfone, loopback WASAPI
│   ├── decode.rs      decodifica e reamostra arquivos para a taxa de cada saída
│   └── replay.rs      buffer circular, mixagem PC + mic, WAV, lista e Lixeira
└── ui/
    ├── mod.rs         app: estado, ações, diálogos, abas, busca
    ├── titlebar.rs    barra de título própria, redimensionar, fundo animado
    ├── sidebar.rs     roteamento de áudio, replay, reprodução
    ├── pads.rs        grade de sons, arrastar para reordenar, faixa “tocando”
    ├── replay_list.rs aba Gravados (lista, seleção, apagar)
    ├── trim_editor.rs editor de início/fim com forma de onda
    └── theme.rs       cores, fontes, botões, checkbox quadrado, diálogos
installer/
├── EchoPad.iss        roteiro do Inno Setup
└── build.ps1          compila e gera o instalador
```

Decisões que importam:

- **Os dispositivos abrem fora da thread da interface.** Alguns drivers de áudio do Windows
  travam por segundos ao abrir um stream; a `Engine` faz tudo numa thread própria e avisa a
  interface quando termina (*Iniciando áudio…*).
- **Cada saída tem seu próprio mixer** (`OutputState`), na taxa do dispositivo. O `Player`
  toca o mesmo som em todas (cabo virtual + monitor) e **Só pra mim** pula o cabo.
- **Ao reabrir os dispositivos, as saídas antigas são silenciadas antes de fechar**, para que
  um driver lento não continue tocando fora do alcance do *Parar tudo*.
- **Replay** = loopback WASAPI da saída + histórico do microfone, mixados só na hora de salvar.

## Problemas comuns

| Sintoma | O que fazer |
| --- | --- |
| *Cabo virtual não encontrado* | Instale o VB-Cable, **reinicie o PC** e clique em **⟳**. |
| Fica em *Iniciando áudio…* | O driver de áudio travou. Reinicie o PC; se repetir, desligue *Gravar continuamente*. |
| Ninguém ouve os sons | No app de voz o microfone deve ser *CABLE Output*; confira se **Só pra mim** está desligado. |
| Não ouço os sons | Ligue *Monitor → Ouvir os sons também* e escolha seu fone. |
| Atalho “já está em uso” | Outro programa registrou a mesma combinação: escolha outra. |
| Som cortado na chamada | Desligue a supressão de ruído e a detecção automática de sensibilidade. |

## VB-Cable e licença

O [VB-Cable](https://vb-cable.com) é um driver *donationware* da VB-Audio (Vincent Burel) e
não faz parte deste projeto. A licença dele **não permite embutir o VB-Cable no instalador de
outro programa sem autorização do autor**; por isso o `EchoPad-Setup.exe` deste repositório é
para **uso pessoal** e não deve ser redistribuído. Se você gostou do VB-Cable, considere fazer
uma doação em [vb-audio.com](https://vb-audio.com).
