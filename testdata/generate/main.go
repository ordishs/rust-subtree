// Generates golden fixture files from the real go-subtree library so the
// Rust port can prove byte-identical wire formats and identical hashes.
//
// Usage: go run . <output-dir>
package main

import (
	"encoding/json"
	"fmt"
	"log"
	"os"
	"path/filepath"

	"github.com/bsv-blockchain/go-bt/v2"
	"github.com/bsv-blockchain/go-bt/v2/chainhash"
	subtree "github.com/bsv-blockchain/go-subtree"
)

const baseTxHex = "010000000000000000ef0158ef6d539bf88c850103fa127a92775af48dba580c36bbde4dc6d8b9da83256d050000006a47304402200ca69c5672d0e0471cd4ff1f9993f16103fc29b98f71e1a9760c828b22cae61c0220705e14aa6f3149130c3a6aa8387c51e4c80c6ae52297b2dabfd68423d717be4541210286dbe9cd647f83a4a6b29d2a2d3227a897a4904dc31769502cb013cbe5044dddffffffff8c2f6002000000001976a914308254c746057d189221c36418ba93337de33bc988ac03002d3101000000001976a91498cde576de501ceb5bb1962c6e49a4d1af17730788ac80969800000000001976a914eb7772212c334c0bdccee75c0369aa675fc21d2088ac706b9600000000001976a914a32f7eaae3afd5f73a2d6009b93f91aa11d16eef88ac00000000"

func main() {
	if len(os.Args) != 2 {
		log.Fatal("usage: go run . <output-dir>")
	}

	outDir := os.Args[1]
	if err := os.MkdirAll(outDir, 0o755); err != nil {
		log.Fatal(err)
	}

	write := func(name string, b []byte) {
		if err := os.WriteFile(filepath.Join(outDir, name), b, 0o644); err != nil {
			log.Fatal(err)
		}
	}

	manifest := map[string]any{}

	// ------------------------------------------------------------------
	// 1. Subtree with 13 nodes (non-power-of-two fill) and 2 conflicting
	// ------------------------------------------------------------------
	hashes := make([]chainhash.Hash, 13)
	for i := range hashes {
		hashes[i] = chainhash.HashH([]byte{byte(i), byte(i >> 8)})
	}

	st, err := subtree.NewTree(4) // 16 slots
	if err != nil {
		log.Fatal(err)
	}

	for i, h := range hashes {
		if err := st.AddNode(h, uint64(i*111+1), uint64(i*13+7)); err != nil {
			log.Fatal(err)
		}
	}

	if err := st.AddConflictingNode(hashes[3]); err != nil {
		log.Fatal(err)
	}
	if err := st.AddConflictingNode(hashes[7]); err != nil {
		log.Fatal(err)
	}

	stBytes, err := st.Serialize()
	if err != nil {
		log.Fatal(err)
	}
	write("subtree.bin", stBytes)

	nodesBytes, err := st.SerializeNodes()
	if err != nil {
		log.Fatal(err)
	}
	write("subtree_nodes.bin", nodesBytes)

	manifest["subtree_root"] = st.RootHash().String()
	manifest["subtree_fees"] = st.Fees
	manifest["subtree_size_in_bytes"] = st.SizeInBytes
	manifest["subtree_height"] = st.Height

	// padded root lifted to height 6
	padded, err := st.RootHashPadded(6)
	if err != nil {
		log.Fatal(err)
	}
	manifest["subtree_root_padded_6"] = padded.String()

	// merkle proofs for a few leaves
	proofs := map[string][]string{}
	for _, index := range []int{0, 5, 12} {
		proof, err := st.GetMerkleProof(index)
		if err != nil {
			log.Fatal(err)
		}

		strs := make([]string, len(proof))
		for i, p := range proof {
			strs[i] = p.String()
		}
		proofs[fmt.Sprintf("%d", index)] = strs
	}
	manifest["merkle_proofs"] = proofs

	// ------------------------------------------------------------------
	// 2. Coinbase merkle proof across two chained subtrees
	// ------------------------------------------------------------------
	st1, _ := subtree.NewTree(2)
	st2, _ := subtree.NewTree(2)
	for i := 0; i < 4; i++ {
		_ = st1.AddNode(hashes[i], uint64(i+10), 0)
		_ = st2.AddNode(hashes[i+4], uint64(i+20), 0)
	}

	cbProof, err := subtree.GetMerkleProofForCoinbase([]*subtree.Subtree{st1, st2})
	if err != nil {
		log.Fatal(err)
	}

	cbStrs := make([]string, len(cbProof))
	for i, p := range cbProof {
		cbStrs[i] = p.String()
	}
	manifest["coinbase_proof"] = cbStrs

	// ------------------------------------------------------------------
	// 3. TxInpoints (packed, multi-parent multi-vout)
	// ------------------------------------------------------------------
	p := subtree.NewTxInpointsFromPacked(
		[]chainhash.Hash{hashes[0], hashes[1]},
		[]uint32{2, 0, 5, 1, 3},
	)

	pBytes, err := p.Serialize()
	if err != nil {
		log.Fatal(err)
	}
	write("inpoints.bin", pBytes)

	// TxInpoints from the base tx
	baseTx, err := bt.NewTxFromString(baseTxHex)
	if err != nil {
		log.Fatal(err)
	}

	pTx, err := subtree.NewTxInpointsFromTx(baseTx)
	if err != nil {
		log.Fatal(err)
	}

	pTxBytes, err := pTx.Serialize()
	if err != nil {
		log.Fatal(err)
	}
	write("inpoints_tx.bin", pTxBytes)

	manifest["base_txid"] = baseTx.TxID()

	// ------------------------------------------------------------------
	// 4. SubtreeData + SubtreeMeta over 4 versions of the base tx
	// ------------------------------------------------------------------
	txs := make([]*bt.Tx, 4)
	txids := make([]string, 4)
	for i := range txs {
		txs[i] = baseTx.Clone()
		txs[i].Version = uint32(i + 1)
		txids[i] = txs[i].TxID()
	}
	manifest["data_txids"] = txids

	dataSubtree, _ := subtree.NewTree(2)
	for i, tx := range txs {
		if err := dataSubtree.AddNode(*tx.TxIDChainHash(), 111, uint64(i+1)); err != nil {
			log.Fatal(err)
		}
	}
	manifest["data_subtree_root"] = dataSubtree.RootHash().String()

	sd := subtree.NewSubtreeData(dataSubtree)
	for i, tx := range txs {
		if err := sd.AddTx(tx, i); err != nil {
			log.Fatal(err)
		}
	}

	sdBytes, err := sd.Serialize()
	if err != nil {
		log.Fatal(err)
	}
	write("data.bin", sdBytes)

	sm := subtree.NewSubtreeMeta(dataSubtree)
	for _, tx := range txs {
		if err := sm.SetTxInpointsFromTx(tx); err != nil {
			log.Fatal(err)
		}
	}

	smBytes, err := sm.Serialize()
	if err != nil {
		log.Fatal(err)
	}
	write("meta.bin", smBytes)

	// ------------------------------------------------------------------
	// 5. Subtree led by a coinbase placeholder node
	// ------------------------------------------------------------------
	cbSubtree, _ := subtree.NewTree(2)
	if err := cbSubtree.AddCoinbaseNode(); err != nil {
		log.Fatal(err)
	}
	for i := 0; i < 3; i++ {
		_ = cbSubtree.AddNode(hashes[i], uint64(i+1), uint64(i+1))
	}

	cbBytes, err := cbSubtree.Serialize()
	if err != nil {
		log.Fatal(err)
	}
	write("subtree_coinbase.bin", cbBytes)
	manifest["coinbase_subtree_root"] = cbSubtree.RootHash().String()

	mBytes, err := json.MarshalIndent(manifest, "", "  ")
	if err != nil {
		log.Fatal(err)
	}
	write("manifest.json", append(mBytes, '\n'))

	fmt.Println("fixtures written to", outDir)
}
