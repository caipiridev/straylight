# The Rusty Thruster visitor app

From `apps/ta`, run `npm run dev:visitor` to open the visitor app on port 5174. Use `npm run build:visitor` for static files in `visitor/dist`. The app queries Stillness on Sui testnet directly. Browse stock and order virtual drinks without the game, TA desktop or a wallet. For the character check, open http://127.0.0.1:5174/ in Brave with EVE Vault enabled. A standalone HTML file may require the extension’s file access setting.

From Straylight, open The Rusty Thruster and choose **Open visitor dApp**. The desktop and Brave console use the same visitor build served on loopback. A failed balance read keeps the last available balances for that bay in the current page and shows when they were retrieved.

The [public visitor dApp](https://the-rusty-thruster.netlify.app/) is hosted on Netlify. To update it, build the visitor app and upload `visitor/dist` to the existing `the-rusty-thruster` project's deploy dropzone.

## Verified on Stillness

On 23 December 2026, an anonymous read found both DES modules on structure `1000001838362`, with 12 stacks and three stacks respectively. Public access was off, the policy had an attached character manifest and no action overrides, and both DES modules had power at the last grid settlement. Anonymous inventory reads show the policy summary, volume, last recorded power grant and stock without fetching the roster or other inventory balance tables. When a visitor connects EVE Vault, the app reads the linked manifest and compares it with Stillness character AccessCaps directly held by the selected Sui testnet account. The page shows matches for that account and does not publish the roster.

## Visitor permissions

| Rider | What the browser can establish | Limits of the initial app |
| --- | --- | --- |
| Anonymous guest | Both bays’ stock, capacity and last recorded power grant are public. | A stock balance conveys no pickup permission or offer to trade. |
| Listed character | The general access policy follows a character manifest. Membership can satisfy an access requirement when the action resolves through this policy. | An actual transaction must prove control of the listed character. The character check reports current list membership. Eligibility for a specific exchange also depends on the action’s requirements. |
| TORC member | The policy read showed a character manifest and no rule that independently grants TORC access. | TORC membership alone does not establish access to this pub. |
| Operator | Existing TA owner-only transfers between these two bays passed unsigned simulation. | Live settlement and rider write workflows are still unconfirmed. |

The contract’s chain-to-chain deposit path requires an authorized request, power and a source from the same entity or a docked entity. Moving items between game cargo and a DES goes through the separate bridge functions, which require an approved gas sponsor, power and access. The pub exposes module-specific bridge actions. A guest wallet signature and a place on the list are insufficient to establish a browser-only game cargo transfer. A supported docking, authorization and sponsorship flow must be verified before enabling that action.

A fresh public Stillness read found `bridge_in` and `bridge_out` actions for both bays under the pub's admin actions, and an empty owner-action table. The assembled pub follows its character manifest with public access off and no action overrides. A docked listed rider still needs to test the game's sponsored withdrawal into ordinary cargo. A dApp transfer into a rider's own DES would need a configured chain-to-chain action.

Unsigned simulations against live Stillness used a public wallet that holds a listed rider's AccessCap. Both game-to-DES and DES-to-game routes for both bays reached the sponsor check and aborted with `EUnauthorizedSponsor`. No signed or sponsored transaction was tested. The pub was not docked to another entity and exposed only the game bridge actions for its two bays. Chain-to-chain movement between docked entities is a different workflow.

## Public sponsorship API

[EVE Vault's Cycle 8 gateway](https://github.com/evefrontier/builder-documentation/blob/3a6f4ecf09b19b8edcc21bda162e6f365e82ae46/cycle/8/tools/interfacing-with-the-eve-frontier-world.md#L71-L84) prepares sponsored transactions for metadata, the assembly power grid and manifest management. The [wallet action allowlist](https://github.com/evefrontier/wallet-core/blob/251dc92b6fc6ebff64bfd322a06463c3184a7558/src/sponsored-transaction/actions.ts) also omits both game cargo bridge directions. The visitor app has no documented way to obtain the approved sponsor required for a client-free game cargo deposit or withdrawal on Stillness.

[Fenris's trading-post example](https://github.com/evefrontier/builder-documentation/blob/3a6f4ecf09b19b8edcc21bda162e6f365e82ae46/cycle/8/smart-contracts/tutorial-trading-post.md#L37-L43) moves items that have already entered on-chain inventories. It requires the rider's ship to be docked, the rider to authorize spending from their ship and the operator to have configured the trade. The example runs against a local Sui network. A live browser flow for the pub has yet to be verified.

## Localnet pickup test

The [pickup fixture](localnet/check-pickup.ts) uses Fenris's [trading-post scaffold at commit `a741427`](https://github.com/evefrontier/builder-scaffold/tree/a7414271460a656c4f1f1decde50546e7c6ec3c1/examples/trading-post), which pins the `1.1.31-snapshot` image. It uses a fresh local manifest, docked fixture ships, and synthetic fuel. The pickup action withdraws one exact variant and quantity under the pub's manifest, then deposits into the rider's DES using their ship AccessCap in the same transaction. The fixture charges no EVE. The quantity restriction applies per transaction, so this fixture does not enforce a one-time claim.

Use a fresh dedicated scaffold checkout and Docker. Before starting, bind the Sui ports in `examples/localnet/compose.yaml` to `127.0.0.1` for local use. From the scaffold's `examples/trading-post` directory, copy the fixture into `scripts/src` and run:

```sh
cp /path/to/straylight/apps/ta/visitor/localnet/check-pickup.ts scripts/src/straylight-pickup.ts
pnpm localnet:start
pnpm install --frozen-lockfile
pnpm game:setup
pnpm --filter frontier-trade-scripts exec tsx src/straylight-pickup.ts
```

Recreate that dedicated local chain before running the pickup fixture again. The fixture creates a manifest and an owner action and settles one transfer using disposable local accounts. It uses unsigned simulations to check rejections and never connects to Stillness.

Verified on the pinned local snapshot. The listed, docked rider passed unsigned simulation and received exactly 1 kg in their DES after local settlement. The pub lost exactly 1 kg and neither EVE balance changed. Unsigned simulations rejected an unlisted rider, a character removed from the manifest, an undocked rider, excess quantity, and mismatched type or variant. The simulator left both inventories unchanged. Stillness settlement and the in-game route into ordinary ship cargo are separate checks.

## Localnet shop test

The [shop check](localnet/check-shop.ts) runs [`src/shop.mjs`](../src/shop.mjs), the code meant for the app, against a disposable local chain with the [payment contract](../contracts/shop/sources/payment.move). It sells all four products and then tries to cheat the shop. Put a scaffold checkout at commit `a741427` under your home folder so Docker can share it, and rename its container to `straylight-shop` in `compose.yaml` and `localnet.ts`. Then, from `examples/trading-post`:

```sh
cp -R /path/to/straylight/apps/ta/contracts/shop move/shop
cp /path/to/straylight/apps/ta/visitor/localnet/check-shop.ts scripts/src/
pnpm install --frozen-lockfile && pnpm localnet:start && pnpm game:setup
mkdir -p scripts/.state
node ../localnet/localnet.ts move-test move/shop
cd scripts && SHOP_MODULE=/path/to/straylight/apps/ta/src/shop.mjs npx tsx src/check-shop.ts
```

Each run needs a fresh chain: `pnpm localnet:stop`, then start and set up again.

## Build the payment contract for Stillness

The payment contract is live at `0x9a2bfee5952730061306d2107276627895b71457de82642f7505f695cdf99ded`, set as `paymentPackage` in `src/shop.mjs`. To build it again, use Sui CLI 1.86.0 and a copy of the scaffold with the contract in `move/shop`:

1. In `vendor/world-contracts/contracts/core/Published.toml`, set `published-at` under `[published.live]` to the current live core package and `version` to its version. Keep `original-id`.
2. Add `live = "4c78adac"` under `[environments]` in the contract's `Move.toml`.
3. Run `sui move build --build-env live --no-tree-shaking --dump-bytecode-as-base64` and publish the printed `modules` with their `dependencies`. The last publish cost 1.05 SUI.

## Ghost Protocol testing on macOS

Riders must dock at The Rusty Thruster before trading. The visitor page remains useful for checking stock and manifest membership before arrival. Ghost Protocol runs alongside each rider's local game client, which governs what the connected character can read and do.

The installed Stillness client on macOS bundles Ghost Protocol 1.0.0+495 at:

```sh
ghost_protocol="$HOME/Library/Application Support/EVE Frontier/SharedCache/stillness/EVE.app/Contents/Resources/build/bin64/ghostprotocol"
"$ghost_protocol" --version
"$ghost_protocol" list
```

Enter with your character and enable **Allow external programs** under **Settings → Ghost Protocol**. Request pairing for the local Straylight program and approve it in the game:

```sh
pilot="Your pilot"
"$ghost_protocol" --character "$pilot" pair --program Straylight --scopes observe,nav,cargo,player,ship,combat,fleet,industry,build,character,social,ui
"$ghost_protocol" --character "$pilot" --program Straylight catalog
```

The Codex MCP server is named `ghostprotocol`. It launches the same executable with the argument list `["--program", "Straylight", "mcp"]`.

### Live read-only check on 23 December 2026

The pairing and MCP initialization succeeded. The live catalog contained 300 commands and 44 events. `get_dock_status` returned `docked: false` and `target_id: null`, and `get_vitals` returned `docked_point_id: null`. Use `list_nearby` to resolve the current ball ID by matching the pub's stable item ID `1000001838362`. `get_assembly_panel` used that ball ID to return the same creation ID, `docked: false` and two online DES modules, `1000001843050` and `1000001899728`.

The catalog has no explicit DES inventory or transfer command. `list_storage` returned `not_a_storage` for the pub's ball ID and for both module item IDs while undocked. `get_structure_chain` resolved the pub entity and returned no inventories. It did not resolve either module ID as a nearby object. The catalog describes `list_dock_hold` as a shared, take-only port hold and describes generic storage transfers for Field Storage and Smart Storage Units. Smart Storage Unit transfers require the wallet scope, which this pairing did not request.

### Docked owner check

At the user's request, Ghost Protocol flew the pilot into range and docked at the pub. After capture, `get_dock_status` returned `docked: true` and cleared `target_id`. `get_assembly_panel` confirmed `docked: true` for creation ID `1000001838362` and showed both DES modules online. For this assembly dock, `get_vitals` still reported a null `docked_point_id` and `get_dock_services` returned `not_docked`. Use the Assembly Panel's docked flag and creation ID to identify this dock.

`list_storage` returned `docked` for both module IDs after the clamp seated. The Assembly Panel exposes module identity and power. Guest DES access still needs verification with a listed rider. A live trade test would require a user-approved transfer with before-and-after checks of both inventories. This session submitted no transfers. The earlier unsigned simulations are recorded above.

### Fitted clamp check

The initial automatic dock selected a pair of section connectors. After undocking, `list_dock_ports` reported a separate `dock` lane with one ready port per side. The fitted aft clamp on the ship appeared as `[1000000661978, 0]`, and the upward-facing pub roof clamp as `[1000001838207, 0]`. These are the port tuples returned by `list_dock_ports`. Pass them as `ship_port` and `target_port` to pin this pair. The first pinned plan ended shortly after undocking. The retry once the ship had settled reached capture and then `docked: true`, which the pub's Assembly Panel also confirmed.

### Single-item deposit check

With the pilot docked on the fitted clamps, `available_commands` reported `put_in_storage` unavailable because the ship was docked. `move_to_container` is limited to containers on the same ship. The ship held no Feral Data and had spare Structural Plates. Both DES bays had capacity available and contained zero Structural Plates on the public chain read. No deposit was submitted. The in-game DES transfer still needs to be verified.

## At the bar

The mock menu serves free Rusty Lager, Reactor Stout and Dockside Ginger Beer. The browser tracks orders for the current page visit. Orders are separate from inventory and chain state. Fenris documents EVE Token as on-chain and LUX as in-game currency. This prototype accepts neither.

Sources

- [Fenris Move inventory contract](https://github.com/evefrontier/world-contracts/blob/efc68b755851e7a4373f4a40b3a95236cf9ed264/contracts/inventory/sources/inventory.move#L436)
- [Fenris Move access policy and character checks](https://github.com/evefrontier/world-contracts/blob/efc68b755851e7a4373f4a40b3a95236cf9ed264/contracts/core/sources/access.move#L86)
- [Cycle 8 docking overview](https://www.youtube.com/watch?v=o3nU_p0sfgA)
- [EVE Vault and the Frontier economy](https://github.com/evefrontier/builder-documentation/blob/main/eve-vault/introduction-to-eve-vault.md)
