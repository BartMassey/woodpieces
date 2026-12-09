// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! MiniChess Zobrist hashing.

use crate::board::*;
use crate::moves::*;
use crate::posn::*;

/// A Zobrist table is a big table of random numbers used for hashing a board.
type ZobristTable = [[[[u64; NCOLORS]; NRANKS]; NCOLS]; NROWS];

/// The key for each piece on each square, indexed by row,
/// column, rank and color. The keys, and
/// `ZOBRIST_SIDE_BLACK`, are random numbers made once from
/// the operating system's cryptographic random source
/// (Python's `secrets.randbits(64)`) and written in here,
/// so they cost nothing to make and are the same in every
/// run.
const ZOBRIST_TABLE: ZobristTable = [
    // Row 1.
    [
        // Column a: pawn, knight, bishop, rook, queen, king.
        [
            [0x32cd_0834_d57a_3b39, 0x6dcb_2925_8561_7e4e],
            [0x52a6_ea3e_8d4a_bc75, 0x1757_0c2a_698c_8d91],
            [0x28b2_375b_3e8f_3643, 0x583f_aa32_bec0_8785],
            [0xc08f_768b_6826_6069, 0x92ef_46dd_d76a_4fac],
            [0xdf00_c055_ee8b_267e, 0x10d4_635a_9491_b53e],
            [0xe146_8acd_9e06_e310, 0x8d57_30af_35ef_94b2],
        ],
        // Column b: pawn, knight, bishop, rook, queen, king.
        [
            [0xd725_8276_a3e7_c5cd, 0x6097_ed2e_f72e_2ebd],
            [0x6219_4547_d5d5_ece0, 0x672e_881f_f329_a4a0],
            [0xcb2f_0ba7_4828_2824, 0xb61c_182b_0405_f09a],
            [0xc19c_8951_8dd2_caf8, 0xd188_7442_1dc2_ac74],
            [0x44cf_5e7b_ac14_2b60, 0xc78a_8066_971b_7089],
            [0x07c5_45d2_951a_5b7b, 0x2bdc_d6ed_758c_a894],
        ],
        // Column c: pawn, knight, bishop, rook, queen, king.
        [
            [0xd149_0a4f_f157_87d3, 0xd473_23df_9de2_ea9c],
            [0x84ed_ee63_375b_59c8, 0xf8e3_f539_3670_6a41],
            [0x57ae_1304_86e0_228d, 0x15aa_fc0c_b6d7_3827],
            [0xc182_781b_a8c5_bee9, 0x354f_e4a6_8fa5_d214],
            [0xee2e_537a_b1af_c7ec, 0xe048_f462_8213_b766],
            [0x06b8_c569_bbdc_1e31, 0x3f4c_e69f_3906_674b],
        ],
        // Column d: pawn, knight, bishop, rook, queen, king.
        [
            [0x420b_820d_f87b_9a00, 0xcdee_b6fe_3b48_c473],
            [0xa7ad_c890_12d5_c1dc, 0x8d53_0b91_ed7f_5fff],
            [0xc128_dfd3_11bb_3507, 0x47b0_bfa4_8042_e1c2],
            [0x5c23_04fd_66d9_d0b6, 0xa0c1_49e1_f181_405b],
            [0xa817_4597_c695_1644, 0xba64_3c16_779d_d753],
            [0x1e80_e26f_affc_db5b, 0x2d4c_8ef7_7511_88a9],
        ],
        // Column e: pawn, knight, bishop, rook, queen, king.
        [
            [0xd7cb_077f_8efd_881c, 0x6908_d74f_59a3_9d47],
            [0xfa59_b3a9_daba_4958, 0xafd4_4eda_3fb2_7059],
            [0x7cad_ecce_6e29_fd56, 0xa54a_f7ec_b498_7256],
            [0xf3fc_301b_7d3e_0cfc, 0xb85b_1650_b4d8_a24e],
            [0xc7d6_2c97_2c3a_1b71, 0xd169_28e6_2761_da2f],
            [0x3efe_4f46_cc48_77cd, 0x2dbf_f2a1_e433_7e8a],
        ],
    ],
    // Row 2.
    [
        // Column a: pawn, knight, bishop, rook, queen, king.
        [
            [0xc79f_abad_8e66_63b2, 0x5b3c_4a95_ccd2_210f],
            [0x5a01_7d95_ccb0_ef28, 0xe407_ef1a_3117_6cea],
            [0xe890_9444_074a_a4eb, 0x290e_8006_ed8f_b308],
            [0x1724_ed9e_2185_25bf, 0x0e29_8792_e8ce_b8bf],
            [0xcaae_7163_a2cb_ec57, 0xef41_644e_d549_96d4],
            [0x6e8a_4b0a_5b8d_aa49, 0xe4a7_6691_1e11_cd7f],
        ],
        // Column b: pawn, knight, bishop, rook, queen, king.
        [
            [0xa0ac_ecb0_35b3_ffad, 0x9c7f_a5a9_450e_7123],
            [0x151f_0162_a679_74ac, 0xf0f1_4d3a_d24b_e5dc],
            [0x1445_e675_181b_5ca9, 0x228c_88c5_51b7_fdb0],
            [0x375b_ad88_9cd6_b95e, 0xbd7f_0462_9b26_f1f6],
            [0xf8c6_14f5_e6e6_27fb, 0xad09_84a6_a205_e888],
            [0x4be6_58f6_6b14_0ca9, 0xd615_a0a4_c42e_3e4b],
        ],
        // Column c: pawn, knight, bishop, rook, queen, king.
        [
            [0xb84a_0c64_918b_7866, 0x4629_2069_b53b_1742],
            [0x54d8_c0e8_0d9b_c3a8, 0x93e7_d908_7e06_cf20],
            [0x8a29_ba91_0697_fa20, 0xc540_3ec4_5a5b_dd4a],
            [0xcc32_7354_cf77_9d10, 0x608e_f4ff_27f7_8f56],
            [0xa76b_45e3_0681_6507, 0x0d57_2421_112e_ad62],
            [0x4532_61d8_592c_e385, 0xf307_f866_8fbb_9d40],
        ],
        // Column d: pawn, knight, bishop, rook, queen, king.
        [
            [0xf03d_d9ab_3a4e_bdda, 0x56ec_5e33_afa1_d991],
            [0xb4fc_c69e_5c43_0eeb, 0x939f_7969_52a2_77e5],
            [0x1117_2b43_a657_6066, 0x6242_8fee_d783_6555],
            [0xd585_6590_ee28_2535, 0x65ce_2fad_33ef_5c82],
            [0xf5f1_5c2a_5282_07a6, 0xa0d8_36e0_21ea_623f],
            [0x6c26_9861_7e97_e0b2, 0x3374_ba83_3576_273d],
        ],
        // Column e: pawn, knight, bishop, rook, queen, king.
        [
            [0xf933_de20_e746_b3cc, 0x7082_0314_eafd_906a],
            [0xc545_1fc8_2ee4_7186, 0x2dbd_2f0e_8503_8b32],
            [0x2277_8df6_2a66_0ce7, 0x4492_ac6c_653b_59cf],
            [0x54df_34ee_f431_cda9, 0x2eee_ac43_4e2a_fea4],
            [0xe28f_3b76_90cf_57fb, 0x3d0f_344a_92c2_ddb3],
            [0x5bff_b445_7bb6_0eea, 0xbcf5_220e_b880_fe39],
        ],
    ],
    // Row 3.
    [
        // Column a: pawn, knight, bishop, rook, queen, king.
        [
            [0xb7d4_20a1_68ef_0164, 0xa759_6dfe_2488_8a0f],
            [0xfc73_1318_ce8e_b9df, 0x891f_7ea3_d4c0_2569],
            [0x9bf7_76c9_fae4_5557, 0xd8de_6a24_a7e8_6f5d],
            [0xc54b_f307_9360_5170, 0x5453_30af_d422_f0de],
            [0x364f_aa6f_6175_c11f, 0x53fd_c38a_a740_3481],
            [0x338c_05dc_606f_efe8, 0xb846_8f07_4e4e_616a],
        ],
        // Column b: pawn, knight, bishop, rook, queen, king.
        [
            [0x960b_f3fd_6f19_b7ec, 0xd8fd_5373_06d1_8de9],
            [0xe7db_4b82_b292_7f34, 0xe02e_876a_05a3_9d22],
            [0x8ca0_0d59_a883_9d8d, 0x5604_ab2f_0460_8af8],
            [0xfc63_4013_ea9b_92b2, 0x21d4_d49d_0d0e_f202],
            [0x6ee0_5320_5972_8cfe, 0xcaae_a0a5_31c7_d2d0],
            [0x8d02_be43_2f49_ad2d, 0xb1ed_8a6e_314a_9765],
        ],
        // Column c: pawn, knight, bishop, rook, queen, king.
        [
            [0x2de0_1783_827a_fd7b, 0xa7ec_599a_48c5_e67c],
            [0x32f8_d87d_dbdb_8605, 0x9589_0c57_0de3_c85e],
            [0x4a8c_ab8c_bc86_e8cb, 0x8f2d_152e_362e_a85e],
            [0x7008_4410_14cf_02fe, 0xe0ec_c638_3574_c05b],
            [0xf9b3_ca0c_5fab_bec1, 0x072f_6643_fc21_dedc],
            [0x2dab_7707_bb0b_6fd0, 0x94b0_8eee_da23_08d9],
        ],
        // Column d: pawn, knight, bishop, rook, queen, king.
        [
            [0x84b0_824f_3ff2_57d5, 0x5070_686d_51f0_0ff5],
            [0xeeb9_4aec_d3b7_4a18, 0x4b91_a8a7_47ed_ae1d],
            [0xa99a_7e74_de65_a1a4, 0x32fb_631e_26bd_71cf],
            [0x3d63_13dc_51eb_59af, 0x8bc6_0011_7f9d_418e],
            [0x3ad0_ef18_9b58_0a8c, 0x48c7_0289_4828_db20],
            [0xbb9e_67c0_5d26_6759, 0x96c2_08ba_fcec_f6c4],
        ],
        // Column e: pawn, knight, bishop, rook, queen, king.
        [
            [0x81f6_9d44_c268_0c8d, 0x2047_327e_f9e6_2126],
            [0x0447_217b_b896_55fe, 0xa100_0dd0_2b34_1ed9],
            [0x42ce_3d1f_b1b7_5bdb, 0x1a9e_2e4a_e730_846f],
            [0xa7ca_af04_411d_a82e, 0x7d1d_f71a_403b_117c],
            [0x912e_5484_d47c_1af6, 0x6dd9_463d_075c_f035],
            [0x64ba_0503_7079_9c71, 0x9f09_48f9_a681_8fe0],
        ],
    ],
    // Row 4.
    [
        // Column a: pawn, knight, bishop, rook, queen, king.
        [
            [0x0a4e_2787_fb85_f663, 0xea55_daa2_9252_9e1b],
            [0x4c00_c6b5_88de_224b, 0xee71_be61_8c21_386c],
            [0x35ff_b504_3e7e_8fbd, 0x1345_ef92_7e75_9d12],
            [0xe802_66a8_1007_90fd, 0x2ddb_abf9_9c34_d956],
            [0x2509_d3c5_3304_18f5, 0xd580_decd_49b0_6c84],
            [0x2790_fc80_54c0_728d, 0x5e47_9d51_c0ce_e09e],
        ],
        // Column b: pawn, knight, bishop, rook, queen, king.
        [
            [0xca57_4915_2d5b_d1e9, 0x0ab9_60e9_f189_9d48],
            [0xe058_90bb_921a_4a14, 0x712f_0d6b_4082_a1a6],
            [0xf160_6c48_9168_0360, 0x66d7_11aa_9583_c1b6],
            [0x9070_ef15_4cad_f92f, 0x7bf8_d4e9_1e16_aef0],
            [0xe31b_83df_dc89_771d, 0x025a_2f8c_2c50_a392],
            [0xd84f_8bc8_5b79_2e6f, 0x3d93_fc7f_2398_44c2],
        ],
        // Column c: pawn, knight, bishop, rook, queen, king.
        [
            [0x9044_0f71_4c84_5681, 0xca55_ade2_98de_d44e],
            [0xc5d1_8413_a34f_0412, 0x0a19_39e5_535a_0815],
            [0xbc86_e075_4a46_2519, 0xb226_6138_cfdf_6f2d],
            [0xbfdf_5ca8_c20a_8653, 0x39bd_1f9d_c9e6_b842],
            [0xd572_7659_c5ac_0f96, 0xcbdf_79f0_7008_c51d],
            [0xaf49_8a1f_16d4_9bf9, 0xa15e_67cf_2bba_4a2b],
        ],
        // Column d: pawn, knight, bishop, rook, queen, king.
        [
            [0xe0b9_10fe_addc_d03c, 0xeb6a_f336_3558_3929],
            [0xd3f3_7121_4345_ff84, 0x962e_415e_8f2f_0ad6],
            [0x0b50_6f8b_d56c_a16a, 0x5a8a_c000_9017_f42d],
            [0xc8ff_3a89_0e9a_411e, 0x808a_41aa_fb9d_02e7],
            [0x5567_4acd_5753_9ca1, 0xc7a4_fcaf_8a6a_238f],
            [0xaa0b_cfae_9751_4587, 0xa6e3_6cd1_1140_7df4],
        ],
        // Column e: pawn, knight, bishop, rook, queen, king.
        [
            [0xa8d0_fe27_f6b5_a413, 0x515b_9f9c_f473_e913],
            [0x5528_ade8_6824_c852, 0x494c_89db_b9cb_2b74],
            [0x9d09_44df_439a_dfbe, 0x002b_1df5_1549_ba23],
            [0x56e3_9427_d7aa_92de, 0x0eeb_5e71_14b5_5a86],
            [0x30b9_7143_e4b1_837e, 0x7ee8_0041_3087_a0aa],
            [0x1650_c384_3885_ee1c, 0x8443_3f07_2b72_1fff],
        ],
    ],
    // Row 5.
    [
        // Column a: pawn, knight, bishop, rook, queen, king.
        [
            [0x0901_4ca1_0a1d_2d01, 0x98b0_e015_1685_cad9],
            [0x1848_87d8_d64f_f1cb, 0x251f_4e64_2d9f_6893],
            [0xd68b_f43d_0d9b_aa55, 0x37f9_3cbc_76ec_2202],
            [0x8dfa_52f0_8101_2095, 0x5e91_31c4_fed7_40ee],
            [0x82d1_30a4_cd48_a5d3, 0x5af4_ba7d_f7f3_5e7f],
            [0xb143_eec0_e7ba_7ee5, 0xe780_7d65_4795_74f8],
        ],
        // Column b: pawn, knight, bishop, rook, queen, king.
        [
            [0x33a3_a31f_f77e_a2e0, 0x3a4b_d73f_5324_c4ce],
            [0x4a0a_fe83_8933_58f8, 0xc821_d107_345c_d821],
            [0xe235_ae9a_dc1a_90eb, 0x38a6_6dcb_10c9_dc15],
            [0x905b_2b36_28ff_f68e, 0x365c_a9b0_086b_0649],
            [0x03bb_0899_a61b_a5e2, 0x4dac_ba24_a2e0_7b04],
            [0x5a07_f018_7a1a_0227, 0x7776_c387_cbb4_b49b],
        ],
        // Column c: pawn, knight, bishop, rook, queen, king.
        [
            [0x219b_c14e_0503_909b, 0x0d8e_0c12_e34c_4944],
            [0x692c_1936_4e42_c46c, 0x0b04_a7b1_77fb_8865],
            [0xaa68_ef55_881e_6cd0, 0xaf28_ece3_e495_2822],
            [0xe328_2359_72f1_c4f4, 0xb3d4_df68_4d1e_6aa1],
            [0x75e8_e650_0250_1cae, 0x2c21_f8f9_6592_6d43],
            [0xf1fd_ecce_0a36_abeb, 0x8a41_2c56_6fe1_9f20],
        ],
        // Column d: pawn, knight, bishop, rook, queen, king.
        [
            [0xe8c7_caba_5182_99cf, 0x261d_696f_a8bd_cbdc],
            [0x37b2_c937_a323_cb12, 0xacce_9d4d_9804_5346],
            [0xc00a_37b1_5be9_8a77, 0x3391_e969_323c_5bb0],
            [0xc809_e6fa_dbda_1125, 0xdbc4_a5e7_1e83_bfe8],
            [0x0ee4_02a3_35da_e996, 0xf528_9b97_2ae3_0aea],
            [0xe8f8_fb41_98b9_0fa8, 0x94e9_dec4_d9f4_fddd],
        ],
        // Column e: pawn, knight, bishop, rook, queen, king.
        [
            [0x7e48_9ba0_f531_5e4d, 0xe96e_7bbf_fc3c_c7ab],
            [0xb105_f55d_ba26_220a, 0xe994_ffea_1d9f_5d10],
            [0x2532_b476_e361_ba57, 0xcef9_e73f_9269_030d],
            [0x43fc_6d0f_106e_9e9d, 0xbc0b_9cd3_453e_7a7d],
            [0xf3d1_9d7e_d8e6_c8d8, 0x3e8b_bc85_8a04_55e8],
            [0x1039_ed75_e383_37cd, 0xc5e0_b3fb_c2b5_9e87],
        ],
    ],
    // Row 6.
    [
        // Column a: pawn, knight, bishop, rook, queen, king.
        [
            [0xc87e_a05a_1211_161a, 0x2eaa_8491_d663_067c],
            [0x48fc_342d_726f_10f5, 0x4616_dd2d_15d1_2ee0],
            [0x7511_d906_467f_18da, 0x459b_0e97_e8e7_65ec],
            [0xf323_4c78_6a00_1118, 0x8645_525e_10d8_f5e9],
            [0xdfef_bd0c_95bc_4407, 0xdb60_1cbe_cd2b_4c2d],
            [0xdd40_431e_de81_8d80, 0x7710_ec30_a25c_6e81],
        ],
        // Column b: pawn, knight, bishop, rook, queen, king.
        [
            [0x28aa_49e8_ef54_5418, 0xb9f2_fe51_c53f_4347],
            [0xedbf_7894_4170_80f8, 0x5e7d_ce8c_04ae_8111],
            [0xa50c_27f0_90a1_91db, 0x101c_e504_4a94_d82e],
            [0xefd9_8bee_3471_7390, 0x5f15_bdee_f63a_2465],
            [0x68bd_001f_4f1f_7f69, 0x8f2b_b1fb_8e48_ca04],
            [0x463d_97c5_3912_8a9a, 0x18eb_949b_48e0_2c04],
        ],
        // Column c: pawn, knight, bishop, rook, queen, king.
        [
            [0x2746_8004_52e4_66fb, 0xd209_1866_30ef_9d6a],
            [0x1060_a400_aa1d_03f7, 0xc85f_869d_d0c9_5778],
            [0xdebb_0dfb_0b32_580c, 0xd35b_ccc9_b006_a898],
            [0x8698_452d_be70_bd66, 0xe9bf_172b_2887_b9a0],
            [0xb11b_5843_1489_cd2c, 0x98cc_0acc_bcb8_f34a],
            [0x327f_49e8_0e40_f7bb, 0x442f_c673_05af_22c7],
        ],
        // Column d: pawn, knight, bishop, rook, queen, king.
        [
            [0x8387_6df9_6a0b_4434, 0x3a3a_0ec5_748f_c543],
            [0x6c04_bd0c_1e2b_599e, 0xbd7d_2e7d_e199_3420],
            [0xbcb7_c3ae_be8c_9e49, 0xa5e4_a7ab_d785_14e0],
            [0xf105_73ae_9ce6_1667, 0x0803_184f_0786_8821],
            [0x7629_d536_084d_5dfd, 0x43a0_1b52_bf02_d3f3],
            [0x0f5a_5786_64d7_edec, 0x5250_3907_e6cf_ca39],
        ],
        // Column e: pawn, knight, bishop, rook, queen, king.
        [
            [0xd69d_7cbb_6fb5_ca9e, 0x1710_e97f_932c_9b04],
            [0x81e2_882d_cbf8_ab74, 0xa12f_79c8_e63a_7c38],
            [0x3ed7_be51_2037_b4d4, 0xa472_e19f_0cea_93e7],
            [0x1204_eb41_573f_66d7, 0xf932_8a7d_989e_75ae],
            [0x2387_748b_6be9_8d0c, 0x2df2_850a_e64b_4739],
            [0x7942_74e4_850b_52d6, 0x9b07_c341_0cc5_317c],
        ],
    ],
];

/// We also need a Zobrist key for hashing a position, which includes side-on-move.
const ZOBRIST_SIDE_BLACK: u64 = 0xb18a_5ac0_dd0f_8d93;

impl Board {
    /// Compute the Zobrist hash of a board.
    pub fn zobrist_hash(&self) -> u64 {
        #![allow(clippy::needless_range_loop)]
        let mut h = 0u64;
        for r in 0..NROWS {
            for c in 0..NCOLS {
                match self.squares[r][c] {
                    Empty => (),
                    Full(piece) => {
                        let p = piece.rank as usize;
                        let s = piece.color as usize;
                        h ^= ZOBRIST_TABLE[r][c][p][s]
                    }
                }
            }
        }
        h
    }

    /// Adjust the given Zobrist hash to reflect a move on the board.
    pub fn zobrist_move_hash(&self, h: u64, old_loc: &Loc, new_loc: &Loc, dest: Square) -> u64 {
        let z_piece = |loc: &Loc, piece: Piece| {
            let p = piece.rank as usize;
            let s = piece.color as usize;
            ZOBRIST_TABLE[loc.r][loc.c][p][s]
        };
        let z_square = |loc: &Loc| match self.squares[loc.r][loc.c] {
            Empty => 0,
            Full(piece) => z_piece(loc, piece),
        };
        let old_source_hash = z_square(old_loc);
        let new_source_hash = z_square(new_loc);
        let new_dest_hash = if let Full(dest_piece) = dest {
            z_piece(new_loc, dest_piece)
        } else {
            panic!("no ending piece for move hashing")
        };
        h ^ old_source_hash ^ new_source_hash ^ new_dest_hash
    }
}

impl Posn {
    /// Compute the Zobrist hash of a position.
    pub fn zobrist_hash(&self) -> u64 {
        let h = self.board.zobrist_hash();
        match self.on_move {
            White => h,
            Black => h ^ ZOBRIST_SIDE_BLACK,
        }
    }

    /// Adjust the given Zobrist hash to reflect a change of side.
    pub fn zobrist_side_change_hash(&self, h: u64) -> u64 {
        h ^ ZOBRIST_SIDE_BLACK
    }
}

/// The keys must all be different, and none zero.
#[test]
fn keys_distinct() {
    let mut keys: Vec<u64> = ZOBRIST_TABLE
        .iter()
        .flatten()
        .flatten()
        .flatten()
        .copied()
        .collect();
    keys.push(ZOBRIST_SIDE_BLACK);
    let n = keys.len();
    assert_eq!(n, NROWS * NCOLS * NRANKS * NCOLORS + 1);
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), n);
    assert!(keys[0] != 0);
}

// Just a basic sanity check on a single position.
#[test]
fn check_incremental_hash() {
    let posn_str = "1 W\n\
       kqbnr\n\
       pppPp\n\
       .....\n\
       .....\n\
       PPP.P\n\
       RNBQK\n";
    let mut posn: Posn = posn_str.parse().expect("invalid test position");
    let start_hash = posn.zobrist_hash();
    let capture: Move = "d5-e6".parse().expect("invalid test move");
    let white_queen = Full(Piece {
        rank: Queen,
        color: White,
    });
    let move_hash =
        posn.board
            .zobrist_move_hash(start_hash, &capture.start, &capture.end, white_queen);
    let end_hash = posn.zobrist_side_change_hash(move_hash);
    let _ = posn.make_move(&capture);
    let ref_hash = posn.zobrist_hash();
    assert!(end_hash == ref_hash);
    assert!(posn.hash == ref_hash);
}
