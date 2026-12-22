# Extensions e projeção

Vocabulário em [GLOSSARY.md](../GLOSSARY.md).

## Extensions (arquivo para banco)

Uma extension é escrita à mão e versionada com o repositório. Exemplos de arquivo de check e de diretiva, prontos para copiar, estão em [plugin/examples/README.md](../plugin/examples/README.md).

```bash
omhl load --dry-run
omhl load
```

Retire com `omhl check retire <check-id>` (só para check cujo arquivo sumiu; é definitivo e vale para todos os clones e branches, então só depois de a remoção do arquivo estar mergeada). Trocar de branch não perde nada.

A diretiva sai com `omhl guideline retire <guideline-id> --reason "<motivo>"`, com `--by <id-novo>` quando outra diretiva ou um check ocupa o lugar dela. O arquivo não precisa ter sido apagado, mas a retirada também é definitiva e vale para todos os clones e branches.

## Projeção (banco para arquivo)

```bash
omhl project
```
