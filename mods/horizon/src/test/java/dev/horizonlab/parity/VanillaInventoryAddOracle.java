package dev.horizonlab.parity;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.core.component.DataComponentMap;
import net.minecraft.core.component.DataComponents;
import net.minecraft.util.Unit;
import net.minecraft.world.entity.EntityEquipment;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.GameType;

/**
 * Vanilla Inventory.add on a player's own inventory, for the game-side
 * inventory_add port: whether each stack kind is damaged, and where a
 * damaged, merging and unbreakable stack lands. Placements and the
 * leftover count are printed; Inventory.add's boolean convention differs
 * from the port's, so it is not compared.
 */
public final class VanillaInventoryAddOracle {
    static Object unsafe;
    static Method allocate;

    static Field field(Class<?> type, String name) throws Exception {
        var f = type.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }

    static final class InvPlayer extends Player {
        InvPlayer() { super(null, null); }
        @Override public GameType gameMode() { return GameType.SURVIVAL; }
        @Override public boolean isSpectator() { return false; }
        @Override public boolean isCreative() { return false; }
        @Override public boolean hasInfiniteMaterials() { return false; }
    }

    static ItemStack sword(int count, int damage) {
        var stack = new ItemStack(Items.IRON_SWORD, count);
        if (damage > 0) stack.setDamageValue(damage);
        return stack;
    }

    static ItemStack stick16(int count, int damage, boolean unbreakable) {
        var stack = new ItemStack(Items.STICK, count);
        stack.set(DataComponents.MAX_STACK_SIZE, 16);
        stack.set(DataComponents.MAX_DAMAGE, 10);
        if (damage > 0) stack.set(DataComponents.DAMAGE, damage);
        if (unbreakable) stack.set(DataComponents.UNBREAKABLE, Unit.INSTANCE);
        return stack;
    }

    static Inventory freshInventory() throws Exception {
        var player = (InvPlayer) allocate.invoke(unsafe, InvPlayer.class);
        var inventory = new Inventory(player, new EntityEquipment());
        inventory.setSelectedSlot(0);
        return inventory;
    }

    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        var u = Class.forName("sun.misc.Unsafe");
        unsafe = field(u, "theUnsafe").get(null);
        allocate = u.getMethod("allocateInstance", Class.class);
        // Bootstrap leaves item holders unbound; bind the vanilla default
        // components these cases rely on (sword durability and stack limits,
        // stick and stone stack limits) before creating stacks.
        Items.IRON_SWORD.builtInRegistryHolder().bindComponents(DataComponentMap.builder()
                .set(DataComponents.MAX_STACK_SIZE, 1)
                .set(DataComponents.MAX_DAMAGE, 250)
                .set(DataComponents.DAMAGE, 0).build());
        Items.STICK.builtInRegistryHolder().bindComponents(DataComponentMap.builder()
                .set(DataComponents.MAX_STACK_SIZE, 64).build());
        Items.STONE.builtInRegistryHolder().bindComponents(DataComponentMap.builder()
                .set(DataComponents.MAX_STACK_SIZE, 64).build());
        try (var out = Files.newBufferedWriter(Path.of(args[0]))) {
            var swordDamaged = sword(1, 5);
            out.write("classify sword_damaged " + swordDamaged.isDamaged() + " " + swordDamaged.isDamageableItem() + "\n");
            var swordPristine = sword(1, 0);
            out.write("classify sword_undamaged " + swordPristine.isDamaged() + " " + swordPristine.isDamageableItem() + "\n");
            var swordUnbreakable = sword(1, 5);
            swordUnbreakable.set(DataComponents.UNBREAKABLE, Unit.INSTANCE);
            out.write("classify sword_unbreakable " + swordUnbreakable.isDamaged() + " " + swordUnbreakable.isDamageableItem() + "\n");
            var stickDamageOnly = new ItemStack(Items.STICK, 1);
            stickDamageOnly.set(DataComponents.DAMAGE, 5);
            out.write("classify stick_damage_only " + stickDamageOnly.isDamaged() + " " + stickDamageOnly.isDamageableItem() + "\n");

            // Equal damaged stacks never merge: the whole incoming stack
            // goes into the first free slot.
            var equal = freshInventory();
            equal.setItem(0, sword(2, 5));
            var equalIncoming = sword(3, 5);
            equal.add(equalIncoming);
            out.write("case equal_damaged " + counts(equal, equalIncoming) + "\n");

            // First free slot wins over an equal stack further along.
            var firstFree = freshInventory();
            firstFree.setItem(0, new ItemStack(Items.STONE, 1));
            firstFree.setItem(2, sword(2, 5));
            var firstFreeIncoming = sword(3, 5);
            firstFree.add(firstFreeIncoming);
            out.write("case first_free " + counts(firstFree, firstFreeIncoming) + "\n");

            // A full main inventory leaves the whole damaged stack behind.
            var full = freshInventory();
            for (int i = 0; i < 36; i++) full.setItem(i, sword(2, 5));
            var fullIncoming = sword(3, 5);
            full.add(fullIncoming);
            out.write("case full " + counts(full, fullIncoming) + "\n");

            // An undamaged stack merges onto an equal stack, then a free slot.
            var merge = freshInventory();
            merge.setItem(0, new ItemStack(Items.STONE, 60));
            var mergeIncoming = new ItemStack(Items.STONE, 10);
            merge.add(mergeIncoming);
            out.write("case undamaged_merge " + counts(merge, mergeIncoming) + "\n");

            // An unbreakable damaged stack is not damaged: it merges.
            var unbreakable = freshInventory();
            unbreakable.setItem(0, stick16(2, 5, true));
            var unbreakableIncoming = stick16(3, 5, true);
            unbreakable.add(unbreakableIncoming);
            out.write("case unbreakable_merges " + counts(unbreakable, unbreakableIncoming) + "\n");
        }
    }

    static String counts(Inventory inventory, ItemStack incoming) {
        return inventory.getItem(0).getCount() + " " + inventory.getItem(1).getCount() + " "
                + inventory.getItem(2).getCount() + " " + incoming.getCount() + " "
                + inventory.getItem(0).getDamageValue() + " " + inventory.getItem(1).getDamageValue() + " "
                + inventory.getItem(40).getCount();
    }
}
