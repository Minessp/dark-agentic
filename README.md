# Dark Hub

App desktop (Windows) para criar e operar canais dark no YouTube: caça de ideias outlier, estúdio de canal, produção de vídeos (roteiro, narração, imagens, legendas, thumbnail), agendamento e analytics.

A IA roda pelos **CLIs oficiais logados no seu plano de assinatura**, sem chave de API de IA:

| CLI | Plano | Modelos |
|---|---|---|
| Antigravity (`agy`) | Google AI | Gemini, Claude, GPT |
| Claude Code (`claude`) | Claude Pro/Max | Claude |
| Codex (`codex`) | ChatGPT Plus/Pro | GPT |

## Módulos

- **Canais:** identidade por IA (nome, @handle, descrição, palavras-chave), banner 2560x1440 e avatar, criação do canal (conta de marca), conexão OAuth, branding via API e cofre de credenciais criptografado (DPAPI).
- **Ideias:** busca por nicho via `yt-dlp` e ranking por `views / mediana do canal`.
- **Moldes:** perfil de produção por canal: nicho, idioma, tom, voz, formato (long/short/ambos), estilo e regras.
- **Produção:** roteiro (IA), narração com Edge TTS, fotos (Pixabay com chave grátis, ou Wikimedia Commons sem chave; créditos CC BY entram na descrição), zoom Ken Burns, legendas karaokê e thumbnail. Um vídeo por vez; retoma de onde parou.
- **Fila:** upload com agendamento nativo do YouTube (`publishAt`).
- **Painel:** views, horas, inscritos e receita dos últimos 28 dias.
- **Chat IA:** conversa com qualquer CLI e modelo do seu plano.

## Requisitos

- Windows 10/11 (WebView2)
- FFmpeg com libx264: `winget install Gyan.FFmpeg`
- yt-dlp: `winget install yt-dlp.yt-dlp`
- Pelo menos um CLI de IA logado (ver tabela acima)
- Opcional: chave grátis do [Pixabay](https://pixabay.com/api/docs/) (sem ela, imagens do Wikimedia Commons)
- Um projeto no Google Cloud com YouTube Data API v3 + YouTube Analytics API e um cliente OAuth do tipo *App para computador* (passo a passo na tela Config)

## Desenvolvimento

```sh
pnpm install
pnpm tauri dev          # app em modo dev
cd src-tauri && cargo test   # testes (os marcados com #[ignore] usam rede ou cota de IA)
pnpm tauri build        # instalador em src-tauri/target/release/bundle/nsis
```

Dados ficam em `%APPDATA%\com.darkhub.app` (banco SQLite, kits de canal e vídeos renderizados).
