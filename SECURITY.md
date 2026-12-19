# PolÃ­tica de Seguridad

## Versiones Soportadas

Actualmente proporcionamos actualizaciones de seguridad para las siguientes versiones:

| VersiÃ³n | Soportada |
| ------- | --------- |
| 7.x (actual) | âœ… SÃ­ |
| 6.x | âŒ No |
| 5.x | âŒ No |
| < 5.0 | âŒ No |

## Reportar una Vulnerabilidad

**NO abras un issue pÃºblico** para reportar vulnerabilidades de seguridad.

### Canales de Reporte Privado

1. **GitHub Security Advisories (Preferido)**
   - Ve a la pestaÃ±a **Security** del repositorio
   - Haz clic en **Report a vulnerability**
   - Completa el formulario con detalles tÃ©cnicos

2. **Email Directo**
   - **security@isla360.com**
   - Asunto: `[SECURITY] <nombre-repo> - <descripciÃ³n breve>`

### InformaciÃ³n Requerida

Incluye en tu reporte:

- **DescripciÃ³n** de la vulnerabilidad
- **Pasos para reproducir** (PoC si es posible)
- **Impacto potencial** (quÃ© datos/sistemas afecta)
- **Versiones afectadas** (commit, tag, o versiÃ³n)
- **MitigaciÃ³n temporal** sugerida (si la conoces)
- **Tu informaciÃ³n de contacto** para seguimiento

## Tiempos de Respuesta

| Severidad | Acuse de Recibo | Fix Inicial | Release |
| --------- | --------------- | ----------- | ------- |
| **CrÃ­tico** (RCE, Auth Bypass, Data Leak) | 24h | 72h | 7 dÃ­as |
| **Alto** (XSS, SQLi, SSRF) | 48h | 1 semana | 14 dÃ­as |
| **Medio** (IDOR, Info Disclosure) | 72h | 2 semanas | 30 dÃ­as |
| **Bajo** (Minor Info Leak) | 1 semana | 30 dÃ­as | 90 dÃ­as |

## Proceso de DivulgaciÃ³n

1. **Reporte recibido** â†’ ConfirmaciÃ³n en 24-72h
2. **Triaje** â†’ ValidaciÃ³n y clasificaciÃ³n de severidad
3. **Desarrollo del fix** â†’ En rama privada
4. **Testing** â†’ ValidaciÃ³n exhaustiva
5. **CoordinaciÃ³n** â†’ NotificaciÃ³n al reportero (si aplica CVE)
6. **Release** â†’ PublicaciÃ³n de versiÃ³n parcheada
7. **Advisory** â†’ PublicaciÃ³n de GHSA (GitHub Security Advisory)
8. **DivulgaciÃ³n completa** â†’ 90 dÃ­as despuÃ©s del fix (o antes si ya es pÃºblico)

## Programa de Bug Bounty

Actualmente **no ofrecemos recompensas monetarias**, pero reconocemos pÃºblicamente a investigadores que reporten vulnerabilidades vÃ¡lidas (con su permiso) en:

- `SECURITY.md` Hall of Fame
- Release notes de la versiÃ³n parcheada
- GitHub Security Advisory credits

## Mejores PrÃ¡cticas de Seguridad

### Para Contribuyentes

- **Nunca** commitees secretos (API keys, passwords, tokens)
- Usa `.env.example` para documentar variables requeridas
- Ejecuta `npm audit` / `cargo audit` antes de PRs
- Revisa dependencias con `dependabot` alerts

### Para Despliegues

- Rota secrets cada 90 dÃ­as
- Usa GitHub Environments con protection rules
- Habilita **Required status checks** en branch protection
- Configura **Dependabot security updates** (ya habilitado)

### Para Desarrollo Local

```bash
# Auditar dependencias Node.js
npm audit
npm audit fix

# Auditar dependencias Rust
cargo install cargo-audit
cargo audit

# Verificar secretos antes de commit
git secrets --scan
# O usa: trufflehog, gitleaks
```

## Contacto de Seguridad

- **Email**: security@isla360.com
- **PGP Key**: Disponible en security@isla360.com (solicitar)
- **GitHub**: [@yassercu](https://github.com/yassercu) (para issues no sensibles)

## Reconocimientos

Agradecemos a los siguientes investigadores por su divulgaciÃ³n responsable:

<!-- 
AÃ±adir aquÃ­ cuando haya reportes vÃ¡lidos:
- [Nombre/Handle] - [CVE/GHSA] - [Fecha] - [DescripciÃ³n breve]
-->

---

**Ãšltima actualizaciÃ³n**: 2026-12-19  
**VersiÃ³n**: 1.0  
**PrÃ³xima revisiÃ³n**: 2027-03-19