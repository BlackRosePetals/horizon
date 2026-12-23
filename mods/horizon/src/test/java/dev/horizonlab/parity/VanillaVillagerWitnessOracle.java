package dev.horizonlab.parity;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.Brain;
import net.minecraft.world.entity.ai.gossip.GossipContainer;
import net.minecraft.world.entity.ai.memory.NearestVisibleLivingEntities;
import net.minecraft.world.entity.ai.sensing.Sensing;
import net.minecraft.world.entity.ai.village.ReputationEventType;
import net.minecraft.world.entity.npc.villager.Villager;
import net.minecraft.world.entity.npc.villager.VillagerData;
import net.minecraft.world.entity.player.Player;
import net.minecraft.core.component.DataComponentMap;
import net.minecraft.core.component.DataComponents;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.trading.ItemCost;
import net.minecraft.world.item.trading.MerchantOffer;
import net.minecraft.world.item.trading.MerchantOffers;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;

/** Actual lazy sensor visibility on isolated entities; no server is constructed. */
public final class VanillaVillagerWitnessOracle {
    static Object unsafe;
    static Method allocate;
    static Field field(Class<?> type, String name) throws Exception {
        var f = type.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }
    static <T> T make(Class<T> type) throws Exception {
        return type.cast(allocate.invoke(unsafe, type));
    }
    static final class Actor extends Villager {
        ServerLevel world;
        boolean invisible;
        Brain<Villager> brain;
        Sensing sensing;
        Actor() { super(EntityTypes.VILLAGER, null); }
        @Override public Level level() { return world; }
        @Override public boolean isAlive() { return true; }
        @Override public boolean isSpectator() { return false; }
        @Override public boolean isInvisible() { return invisible; }
        @Override public boolean isDiscrete() { return false; }
        @Override public float getArmorCoverPercentage() { return 0.0F; }
        @Override public ItemStack getItemBySlot(EquipmentSlot slot) { return ItemStack.EMPTY; }
        @Override public Brain<Villager> getBrain() { return brain; }
        @Override public Sensing getSensing() { return sensing; }
        @Override public boolean hasLineOfSight(Entity target) { return true; }
        @Override public VillagerData getVillagerData() { return Villager.createDefaultVillagerData(); }
        @Override public boolean canRestock() { return false; }
    }
    /** The killer/trading player: identity and effect answers only, no session. */
    static final class TraderPlayer extends Player {
        UUID id;
        TraderPlayer() { super(null, null); }
        @Override public UUID getUUID() { return id; }
        @Override public net.minecraft.world.effect.MobEffectInstance getEffect(
                net.minecraft.core.Holder<net.minecraft.world.effect.MobEffect> effect) { return null; }
        @Override public void sendMerchantOffers(int containerId, MerchantOffers offers, int villagerLevel,
                int villagerXp, boolean showProgressBar, boolean canRestock) {}
        @Override public GameType gameMode() { return GameType.SURVIVAL; }
        @Override public boolean isSpectator() { return false; }
        @Override public boolean isCreative() { return false; }
        @Override public boolean hasInfiniteMaterials() { return false; }
    }
    /** A non-merchant menu id for the trading player's open screen, so the price refresh's offer packet is a no-op in TraderPlayer. */
    static final class DummyMenu extends AbstractContainerMenu {
        DummyMenu() { super(null, 0); }
        @Override public ItemStack quickMoveStack(Player player, int slot) { return ItemStack.EMPTY; }
        @Override public boolean stillValid(Player player) { return false; }
    }
    static void setFieldDeep(Object target, String name, Object value) throws Exception {
        for (Class<?> c = target.getClass(); c != null; c = c.getSuperclass()) {
            try {
                var f = c.getDeclaredField(name);
                f.setAccessible(true);
                f.set(target, value);
                return;
            } catch (NoSuchFieldException ignored) {
            }
        }
        throw new NoSuchFieldException(name);
    }
    static Actor actor(ServerLevel world, int id, double x, double z, boolean invisible) throws Exception {
        var actor = make(Actor.class);
        actor.world = world;
        actor.invisible = invisible;
        actor.brain = new Brain<>();
        actor.sensing = new Sensing(actor);
        field(Entity.class, "id").setInt(actor, id);
        field(Entity.class, "position").set(actor, new Vec3(x, 1.0, z));
        return actor;
    }
    static String witnesses(NearestVisibleLivingEntities memory) {
        var ids = new ArrayList<Integer>();
        for (var entity : memory.findAll(e -> e instanceof Villager)) ids.add(entity.getId());
        return ids.toString().replace(" ", "");
    }
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        var u = Class.forName("sun.misc.Unsafe");
        unsafe = field(u, "theUnsafe").get(null);
        allocate = u.getMethod("allocateInstance", Class.class);
        var world = make(ServerLevel.class);
        var victim = actor(world, 1, 0, 0, false);
        var near = actor(world, 2, 10, 0, false);
        var hidden = actor(world, 3, 10, 0, true);
        var diagonal = actor(world, 4, 15, 15, false);
        var close = actor(world, 6, 1.5, 0, true);
        var far = actor(world, 7, 20, 0, false);
        List<LivingEntity> candidates = List.of(near, hidden, diagonal, close, far);
        var memory = new NearestVisibleLivingEntities(world, victim, candidates);
        try (var out = Files.newBufferedWriter(Path.of(args[0]))) {
            out.write("witnesses " + witnesses(memory) + "\n");
            near.invisible = true;
            hidden.invisible = false;
            out.write("cached " + witnesses(memory) + "\n");
            memory = new NearestVisibleLivingEntities(world, victim, candidates);
            out.write("fresh " + witnesses(memory) + "\n");
            // Price refresh: the witness trades with the killer when the
            // VILLAGER_KILLED reputation event lands, so onReputationEventFrom
            // adds the major-negative gossip and re-runs updateSpecialPrices.
            var witness = actor(world, 8, 5, 0, false);
            // Bootstrap leaves item holders unbound; the offer's stacks need
            // their (max-stack) prototypes bound first.
            Items.WHEAT.builtInRegistryHolder().bindComponents(DataComponentMap.builder()
                    .set(DataComponents.MAX_STACK_SIZE, 64).build());
            Items.EMERALD.builtInRegistryHolder().bindComponents(DataComponentMap.builder()
                    .set(DataComponents.MAX_STACK_SIZE, 64).build());
            setFieldDeep(witness, "gossips", new GossipContainer());
            var offers = new MerchantOffers();
            offers.add(new MerchantOffer(new ItemCost(Items.WHEAT, 20), Optional.empty(),
                    new ItemStack(Items.EMERALD, 1), 0, 12, 0, 0.05f));
            witness.setOffers(offers);
            var killer = (TraderPlayer) make(TraderPlayer.class);
            killer.id = new UUID(0L, 101L);
            var menu = (DummyMenu) make(DummyMenu.class);
            setFieldDeep(menu, "containerId", 0);
            killer.containerMenu = menu;
            witness.setTradingPlayer(killer);
            witness.onReputationEventFrom(ReputationEventType.VILLAGER_KILLED, killer);
            out.write("price " + offers.get(0).getSpecialPriceDiff()
                    + " rep " + witness.getPlayerReputation(killer) + "\n");
        }
    }
}
